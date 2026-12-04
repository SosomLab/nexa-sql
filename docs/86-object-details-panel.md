# 86. 객체 상세 패널 — 탐색기 아래 독립 영역 · 유형별 섹션 · 선택·복사 · 축소/확장(2026-09-25 · 100차 mac · T-223)

> 사용자 09-25(다섯 메시지): "View ▸ 객체 상세 = 탐색기를 가로로 나눠 아래에 선택 객체 상세 뷰 · 표시 + 복사 두 목적 · 유형별 내용은 다른 프로그램 참고해 초안" ·
> "우측 줄이기(▾) = 1줄로 줄여 Description만 + 끝에 복사 버튼 · 클릭 = 설명 복사 · 조합키+클릭 = 유형-이름-설명 · 복사됨 효과" ·
> "기본 = 유형별 내용 · 상하/좌우 스크롤 · 선택·복사/붙여넣기 UI · 헤더 = 펼침 ▾ 축소 / 축소 ▴ 확장" · "탐색기와 분리된 독립 영역(스크롤 겹치지 않게)".
> 원천 = [83](83-object-explorer-dbms-trees-and-generate-sql.md)(하위 폴더 표 · Generate SQL) · [85 §4](85-metadata-layers.md)(L3 즉시 채움·회수) · [77](77-data-workbench-architecture.md)(객체 척추).

## 0-1. 루틴 세부 타입(10-02 ㉛)

프로시저·함수의 `extra`(SQL Server = `type_desc` · PG = 오버로드 서명)는 속성 표의 `type`/`signature` 행과 머리줄 칩(`PROCEDURE · SQL_STORED_PROCEDURE`)에 보이고, 탐색기 라벨에는 SQL Server 것을 붙이지 않는다(PG 서명은 이름 구별이라 유지).

## 0. 결론

- **독립 패널** `objdetail.rs`(`DetailPanel`): 탐색기 칸 **아래**, 호스트(`main.rs`)가 배치 — 탐색기 높이를 그만큼 줄이고 사이에 스플리터(`split_d` · 끌면 `explorer.details_h` 기억). 탐색기 스크롤 영역과 겹치지 않는다.
- **머리 줄**(UI 글꼴 · 1줄) = 종류 칩 · **설명**(§209 · 코멘트 없으면 이름) · **▼**(펼침 상태 = 축소) / **▲**(축소 상태 = 확장 · 채운 삼각형) · **복사 버튼**(맨 끝). 축소 = 머리 줄만(설정 `explorer.details_collapsed` 기억).
- **본문**(★ 09-28 사용자 "객체 탐색기와 일치" → **UI 글꼴 · `explorer.font_size`**(폴백 메뉴 글꼴) · 종전 = 편집기 고정폭 · 상자 설정은 `Editors::preview_box` 그대로) = **읽기 전용 텍스트박스**(nexa-ctl `TextBox`) → 선택 · ⌘/Ctrl+C 복사(`edit.copy`) · 상하/좌우 스크롤(줄바꿈 없음) · 유형별 섹션 글.
- **복사 버튼** = 클릭 → 설명(Description · 없으면 이름) · **Shift+클릭** → `종류 - 이름 - 설명` · 복사됨 효과 = `CopyBtn`(1 s 체크 표시 · 다른 복사 버튼과 같은 부품). 조합키 = **Shift**(마우스 사건이 Shift·⌘/Ctrl만 싣고 ⌥/Alt는 없다 · Shift = "더 넓게" 관례).
- **데이터** = `nsql_catalog::object_details(session, &ObjectInfo, GenOpts)` → 섹션 목록(§3) · 탐색기 메타 스레드 `Req::Details`(급한 세션 · 사용자가 보고 있다) → `ExplorerAction::Details` → 패널. CLI `nsql cat detail <객체> [종류]`가 같은 함수(실서버 점검).

## 1. 타 도구 조사(초안 근거 · 기억 기반 요약 · ⚠ 확인 필요)

| 도구 | 위치 | 탭/섹션(테이블) | 그 밖 유형 |
|---|---|---|---|
| **DBeaver** | 편집기 자리 "객체 편집기" 탭 + 네비게이터 아래 **Properties/Description 패널**(옵션) | Properties · Columns · Constraints · Foreign Keys · References · Triggers · Indexes · Partitions · DDL · Data · Virtual | 프로시저 = Properties · Parameters · Source · DDL / 뷰 = Columns · Source · DDL / 스키마 = 객체 수 |
| **Oracle SQL Developer** | 편집기 자리 객체 뷰어 | Columns · Data · Model · Constraints · Grants · Statistics · Triggers · Flashback · Dependencies · Details · Partitions · Indexes · SQL | 패키지 = Code · Errors · Grants · Dependencies · Details / 시퀀스 = Details · Dependencies · SQL |
| **SSMS** | Properties 대화상자 + 객체 탐색기 "Details" 창(⌘/F7 · 목록) | General(속성) · 컬럼·키·인덱스는 **하위 폴더** · Script as | 프로시저 = Properties · Parameters(하위 폴더) · Modify(소스) |
| **DataGrip** | 데이터베이스 탐색기 오른쪽 **Structure/Details 뷰**(빠른 문서) · 편집기 = Data · DDL | Columns(타입·기본·NULL·키) · Keys · Indexes · Foreign keys · DDL | 루틴 = Parameters · Source / 빠른 문서 = 이름·종류·코멘트·DDL 미리보기(**Ctrl+Q**) |
| **Toad(Oracle)** | Schema Browser 오른쪽 패널 | Columns · Indexes · Constraints · Triggers · Data · Script · Grants · Synonyms · Partitions · Subpartitions · Stats/Size · Referential · Used By · Policies | 프로시저 = Source · Errors · Dependencies · Grants |
| **TablePlus** | 하단/편집기 Structure 탭 | Structure(컬럼·인덱스·FK) · DDL | — |
| **pgAdmin** | 오른쪽 Properties/SQL/Statistics/Dependencies/Dependents 탭 | Properties · SQL(DDL) · Statistics · Dependencies | 함수 = Properties · SQL |

공통 = **속성(General) → 컬럼 → 제약/인덱스/트리거 → DDL·소스** 순 · 루틴은 **인자 + 소스** · 아래·오른콽에 붙는 **읽기 전용 텍스트/표**. 우리 초안은 이 순서를 따르고, 유형별 하위 폴더 표(83 §1 = 트리와 같은 원천)를 그대로 섹션으로 쓴다(재발명 0).

## 2. 배치·상호작용

```
┌ 활동 막대 │ 객체 탐색기(검색창 + 트리)                         │ 편집기 …
│           │ …                                                │
│           ├──────── split_d(끌기 = explorer.details_h) ────────┤
│           │ [TABLE] APPDB.DME_I301030  Description…   ▾  ⧉    │  ← 머리 줄(UI 글꼴 · 26 px)
│           │ == Properties (5) ==                              │  ← 본문(고정폭 · 읽기 전용 · 선택/복사/스크롤)
│           │ Property  Value                                   │
│           │ …                                                │
```
- 켜기/끄기 = View ▸ Object Details(팔레트 같음) · 설정 `explorer.details`(off 기본) · 탐색기가 닫혀 있으면 함께 연다.
- 축소(▾) = 머리 줄 하나 = 설명 + 복사 · 확장(▴) = 본문 복원 · `explorer.details_collapsed` 기억.
- 선택 추적 = 탐색기 선택이 바뀌면(`ExplorerSet::selected_target` · 마지막으로 누른 칸) 대상 교체 → 객체 = "상세를 읽는 중…" 뒤 섹션 · 컬럼/잎/스키마 = 즉시 속성만(서버 왕복 0).
- 포커스 = `Focus::Details`(패널 클릭) · 키(이동·선택)는 텍스트박스로 · ⌘/Ctrl+C = 선택 복사 · 편집 키는 읽기 전용이라 무시.
- 마우스 = 패널 안 사건은 탐색기보다 먼저(독립 영역) · 휠 = 본문 스크롤.

- **세로 크기(§214 ⑧ · 사용자 09-26)**: 탐색기|상세 사이 스플리터 `split_d`는 **확장 상태에만**(커서 ↕ · 드래그 = `explorer.details_h`) · 최소 = 머리 줄 + 본문 **4줄**(`DetailPanel::min_h` = `head_h` + `TextBox::line_h`×4 + 여백) · 최대 = 몸통 3/4 · **축소(▼) = 머리 줄만 바닥에** · 띠 없음 · 드래그 불가.

## 3. 유형별 섹션(§209 확정 = **인텔리센스·탐색기 범위 안** · `object_details`/`column_details` · 비는 섹션은 뺀다)

> 09-25 사용자 정정: 소스·DDL·컬럼 목록은 넣지 않는다(트리·Generate SQL 몫). 아래 표의 원안 가운데 굵은 항목만 남았다.

| 대상 | 섹션(순서) | 근거 |
|---|---|---|
| **테이블**(외부/외래 포함) | Properties(**이름 · 설명=코멘트**) → **Primary Key**(이름 · 컬럼) → **Indexes**(이름 · 컬럼 · UNIQUE) — `table_detail` 질의 2 | DBeaver·SQL Developer·DataGrip 공통 순서 |
| **뷰·MV** | Properties(이름 · 설명) → **사용 테이블**(Dependencies 하위 표 · 방언이 지원할 때) | SQL Developer Dependencies |
| 인덱스 | Properties → Columns(인덱스 컬럼) → DDL | Toad Indexes 탭 |
| **프로시저·함수·패키지** | Properties(이름) → **Arguments**(이름 · 타입/방향/기본값) · 패키지 = Procedures/Functions | SQL Developer · DataGrip Parameters |
| 시퀀스·시노님·기타 | Properties → 하위 폴더 표 → DDL(있으면) | pgAdmin SQL |
| **컬럼**(트리에서 컬럼 선택) | Properties(**이름 · 설명=컬럼 코멘트 · 타입 · NOT NULL · 기본값** · 테이블) — 탐색기 값을 즉시 그리고 코멘트만 질의 1(`column_details`) | DataGrip 빠른 문서 |
| **잎**(제약·인덱스·트리거·인자 …) | Properties(주인 · 종류 · 이름 · 부가 · 상태) — 왕복 0 | — |
| 스키마 | Properties(이름) → **Count**(종류별 객체 수 · 메타 L1/L2에서 · 왕복 0 · §208) | DBeaver 스키마 |

- 표 → 글 = `render_table`(열 폭 = 글자 수 최대 · 두 칸 띄움 · 머리글 밑줄) — CLI와 같은 모양이라 복사해 붙여도 정렬이 산다.
- 섹션 제목 = `== 라벨 (n) ==`(i18n · 하위 폴더 라벨은 탐색기와 같은 `sub_msg`).

> **FK 라벨(10-06 · T-178 `ref_cols`)**: 외래 키를 보여 주는 자리(상세 카드 · 탐색기 키 노드)는 `→ 참조 테이블 (참조 컬럼)`으로 참조 컬럼까지 적는다(카탈로그 `KeyDef.ref_cols` → 메타 `KeyEntry.ref_cols` · 비면 테이블만) · Generate SQL(비-MSSQL)도 `REFERENCES t (cols)`.

## 4. 복사 규칙

| 동작 | 결과 | 예 |
|---|---|---|
| 복사 버튼 클릭 | 설명(Description) · 없으면 `스키마.이름` | `PIPELINED` / `APPDB.DME_I301030` |
| **Shift**+클릭 | `종류 - 스키마.이름 - 설명` | `TABLE - APPDB.DME_I301030 - …` |
| 본문 선택 + ⌘/Ctrl+C | 선택 글 | 표 일부 · DDL 일부 |
| 효과 | `CopyBtn` 체크 표시 1 s(다른 복사 버튼과 같음) · 실패 = 상태줄 | |

설명(Description)의 정의(§209·§211·§212 확정) = **테이블·컬럼·객체 모두 코멘트를 DBMS가 준 그대로**(공백 = 공백 · **NULL = 흐린 회색 NULL** · 아직 모름 = 빈 글 · 코멘트 개념이 없는 종류 = NULL) · 스키마 = 이름 · 잎 = 부가, 없으면 이름. 머리 줄에는 종류 칩 옆에 **설명만** 보인다. 컬럼 코멘트는 **테이블 단위 캐시**(`Req::Comments` → `comments_raw` · 테이블을 고를 때 미리 · 컬럼을 처음 고를 때 한 번)라 같은 테이블의 컬럼은 이름 → 설명 교체 없이 즉시.

- **우클릭 편집 메뉴(§214 ⑤)**: 본문 텍스트박스의 nexa-ctl `EditMenu`(복사 · 전체 선택 · 잘라내기/붙여넣기는 **읽기 전용이라 흐림** = `EditMenuCaps.read_only`) · 팝업 층(`paint_popup` · `set_popup_deferred`) · 열려 있으면 마우스·키 전부 메뉴로 · 바깥 클릭 = 닫고 그 클릭 진행(`open_menus` 2048) · 복사 = 선택(없으면 전체) → `DetailAction::Copy`. 한글 자모는 읽기 전용 상자에서 조합하지 않는다(nexa-ctl · §214 ⑥).

## 5. 층·부하(85 §3 L2 · §4 L3)

- ★ **L2 코멘트 워머(§212)**: 관계 폴더(Tables/Views/MV)가 읽힌 스키마마다 `schema_comments_raw`(질의 2 · 백그라운드 세션 · `meta.warm_idle_ms` 간격 · 한 번에 하나)로 테이블·컬럼 코멘트를 **객체 목록(MetaStore)** 에 채운다(`ObjEntry.comment` · `Snapshot.col_comments` · `comment_schemas`) — 패널은 `comments_of`로 왕복 0 · 아직 없으면 테이블 단위 `Req::Comments` 1회. 설정 `meta.warm_comments`(on). 실측 스키마당 0.5~4.5 s(APPDB_SB 24k 컬럼). ★ **T-348(10-15)** = 코멘트는 객체 id가 아니라 **(스키마, 소문자 이름) 지도** `Snapshot::schema_comments`에 먼저 담는다 → L1 이름 등재 **순서와 무관**(종전 = 이름이 등재된 객체에만 붙이고 "완료" 표시 → 뒤에 등재된 객체는 영영 코멘트 없음 · 스키마 이름 미등재면 조용히 버림) · `comments_of`는 지도에서 답하고 · `load_names_x`가 이름을 새로 등재하면 지도의 코멘트를 `ObjEntry.comment`/`col_comments`에 붙인다(`apply_schema_comments` 한 자리) · 시험 `schema_comments_survive_names_arriving_later`.

- 선택마다 카탈로그 질의 = 속성 0 · 컬럼 1 · 하위 폴더 종류 수(비면 0행 응답) · 소스/DDL 1 → 테이블 ≈ 6~9 질의(각 수십 ms · 급한 메타 세션 · 26 §8 등재). 같은 객체를 다시 골라도 다시 읽는다(원안 · 캐시 없음 = 최신 · 후속 = 짧은 LRU) → §5-1 ✅(`detail_cache` · T-227 1차) (11-01 정합).
- 메모리 = 섹션 글 하나(수 KB~수백 KB DDL) · 패널을 끄면 대상 비움.

### 5-1. 상세 캐시(§219 · 사용자 09-26 "이미 본 대상인데 깜빡이며 다시 채워진다")

| 항목 | 규칙 |
|---|---|
| 저장 | 서버 응답(섹션)을 서버 칸(`Explorer.detail_cache`)에 `DetailTarget::key`로 · 바이트는 `MetaDetail` 원장(메모리 창·`mem.dump`) |
| 조회 | 같은 대상 재선택 = 캐시를 **즉시** 그린다(깜빡임 0 · 왕복 0) · TTL([85 §4](85-metadata-layers.md) `meta.detail_ttl_secs`) 지났거나 `dirty`면 **보이는 채로** 다시 읽어 도착 시 교체 |
| 회수 | 유휴 30초 틱(`reclaim_meta`) · TTL·개수 상한 규칙과 값 = [85 §4](85-metadata-layers.md) L3 행(`meta.detail_ttl_secs` · `meta.detail_max`) (11-01 정합) |
| **무효화(사용자 의도 누락 0)** | 새로 고침이 닿는 범위의 항목에 `dirty` 전파 → 다음 클릭에 다시 읽는다: ① 우클릭 Refresh/F5(`refresh(i)` · 루트 = 전부 · 스키마/폴더 = 그 스키마 · 객체/하위/컬럼 = 그 객체) ② DDL 반영(`apply_ddl` · 대상 객체) ③ 메타 갱신 ⌘⇧R(`refresh_meta` · 스키마/전부) ④ 스키마 목록 다시 읽기·접속 교체·해제 = 전부 비움 · 열쇠 매칭은 순수 함수 `detail_key_hit`(시험) |

| 코멘트 캐시 연동(§229 · T-227 후속) | 같은 무효화 범위를 `Explorer::take_detail_invalidations`로 호스트가 가져가 상세 패널의 테이블 코멘트 캐시(`DetailPanel::forget_comments` · 전부/스키마/테이블)를 버리고 보이는 대상은 다시 채운다(`sync_detail_target(true)`) — 새로 고침 뒤 옛 코멘트가 남던 틈 제거 |
| **서버 구분(11-09 · 결함 수정)** | 패널 코멘트 캐시 열쇠 = `서버 태그|스키마.테이블`(`worker::server_tag` = `same_server`와 같은 필드 · `DetailPanel::set_conn_tag`) · 동기화 열쇠 `detail_key`도 태그를 앞에 — 다른 서버의 같은 이름 테이블을 "같은 대상"으로 보고 건너뛰던 결함 · `ExplorerAction::Comments` 응답은 **요청한 칸**(`server` 필드)에 기록(응답 전에 칸이 바뀌어도 엉뚱한 칸에 안 들어감) · [journal 11-09 §1](journal/2026-11-09.md) |

### 5-2. 지연 로딩(09-28 · 사용자 "1줄 모드면 Description만 필요 — 펼치는 시점에 조회" · [61 §1-8](61-core-design-and-working-rules.md))

| 상태 | 읽는 것 | 안 읽는 것 |
|---|---|---|
| 접힘(한 줄) | 머리 줄 = 종류 칩 + **설명**(코멘트 · 메타 L2 워머/패널 캐시 · 없으면 테이블 단위 한 번) | 상세 섹션(`object_details` 왕복 없음) |
| ▲ 펼침 | `DetailAction::Collapsed(false)` → `sync_detail_target(true)` → 캐시(§5-1)에 있으면 **즉시 배정**(왕복 0) · 없거나 TTL/`dirty`면 그때 청한다 | — |
| 펼친 채 선택 이동 | 종전대로(캐시 즉시 · 아니면 청함) | — |

`sync_detail_target`이 접힘이면 `request_details`를 건너뛴다 — 목록을 빠르게 훑는 동안 상세 왕복이 0이 되어 메타 세션 부하가 줄고, 펼침 첫 화면은 캐시 적중이면 종전과 같이 즉시다.

## 6. 설정

| 키 | 기본 | 뜻 |
|---|---|---|
| `explorer.details` | off | 패널 켬(View ▸ Object Details) |
| `explorer.details_h` | 240 | 높이(px · 스플리터 끌기 기억 · 80~1200) |
| `explorer.details_collapsed` | off | 축소 상태 기억 |
| `gen.*` | (83 §3-1) | DDL 섹션의 생성 옵션 |

## 7. 자체 점검(09-25 · 키 주입 0)

- 단위 = `cargo test -p nsql-catalog detail`(`render_table` 정렬 · 소스 종류) · 실서버 CLI = `nsql cat -c APPDB -s APPDB detail DME_I301030`(Properties · Columns 9 · Constraints · Indexes · DDL) · `nsql cat -c PLANDB detail <proc> procedure`.
- GUI(격리 · 데모 SQLite · `explorer.details=on`) = `@after:1500:explorer.expand1,@after:2500:explorer.expand2,@after:3500:explorer.select3,@after:5000:details.dump:<파일>` → `== Properties (4) == … == Columns (3) == … == Constraints (1) ==`(dept) · 기동 명령 `explorer.select<row>` 신설.
- 실기 U-166 = View ▸ 객체 상세 → 테이블 클릭 = 섹션 · ▾/▴ · 복사 · Shift+복사 · 본문 선택 ⌘C · 스플리터 끌기 · 탐색기 스크롤과 겹치지 않음.

> **10-05(T-179)**: 머리 줄 더블클릭 = 소스/DDL을 편집기 새 탭으로(종전) · **Shift+F4 / 팔레트 `obj.info`** = 패널의 **지금 내용 전체**(머리 줄 + 섹션 글)를 읽기 전용 뷰 탭 `ℹ 스키마.이름`으로(비교·복사·검색용 · 같은 객체 한 탭 · 섹션을 새로 청하지 않음 = 지연 로딩 그대로 · 컬럼은 이 패널의 섹션이 아니므로 정보 탭에도 없다) · 팔레트 `obj.rows` = 패널 대상 테이블·뷰를 `select_template`으로 새 결과 탭에.

## 8. 남은 것(T-225)

- ~~스키마 객체 수 · 코멘트 = 설명 · 더블클릭 = 편집기 · ▾/▴ 도형~~ ✅ §208 · 남음 = 섹션 접기/탭 · ~~짧은 LRU~~ → §5-1 ✅(`detail_cache` · T-227 1차 (11-01 정합)) · ~~컬럼 선택 시 주인 테이블 요약~~ ✅ 11-21(67fc7ed3 · 사용자 D-482 "이미 가진 값만" = `table` 줄 뒤 테이블 코멘트 · 상태 · 변경 시각 · 빈 값은 줄 없음 · 추가 왕복 0) · 속성 표 컬럼 코멘트 열은 코멘트가 있을 때만. **✗ 12-04 제외(T-225 · 섹션 접기/탭 · 요청이 오면 새 번호)**
