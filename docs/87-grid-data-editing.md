# 87 · 그리드 데이터 편집 — 엑셀식 직접 편집 · 재사용 부품 층(nexa-ctl `gridedit`) + nexa-sql 어댑터(T-182)

> **요청**(사용자 09-26 · Mac 100차): *"그리드에서 데이터를 편집하는 기능 — 데이터 타입·길이·Not Null·Default · 날짜/시간 입력 방법 · LOB/BLOB/CLOB 등 DBMS별 대량 타입(보기) · 한 줄 복제 · 셀/줄/여러 줄 복사·붙여넣기(자동 확장) · 엑셀과 유사하게 직접 설정. 이번 개선으로 그리드의 완성도가 꽤 올라갈 것 — **다른 프로그램에서도 사용할 수 있도록 편집 가능한 그리드를 잘 개선**."*
> **선행 설계**: [77 §2-3 `ChangeSet`](77-data-workbench-architecture.md)(편집 가능 판정 · 덧그리기 · `SqlGen` · 적용 · 안전) · nexa-ui [21 §3-2 셀 안의 컨트롤 · LiveEditor](../../nexa-ui/docs/21-grid-family.md) · [41 SQL 복사 키 규칙](41-sql-copy-key-rules.md) · [43 페치 모델](43-fetch-model-and-result-tabs.md) · [52 세션 통제](52-session-modes.md) · [34 트랜잭션 UX](34-transaction-ux.md) · [56 잠금 방지](56-manual-commit-lock-prevention.md).
> **상태**: 📐 설계(09-26) → ★ **E-1~E-4 구현 · E-5 최소판(09-26 · §10)** → 남은 것 §11.

---

## 0. 한 줄 결론

**편집의 핵심은 DBMS도 그리기도 모르는 부품으로 nexa-ctl에 두고, nexa-sql 그리드는 그 위에 "값 ↔ 문자열 · 메타 ↔ 셀 명세 · 변경 집합 → SQL" 세 어댑터만 얹는다.** 부품 = `nexa_ctl::gridedit` { `CellSpec`(타입·길이·NULL·기본값 · 검증) · `ChangeSet`(셀 수정·행 추가/삭제/복제 · 되돌리기 · 표시 순서) · `paste`(클립보드 행렬 해석 · 자동 확장 적용) · `datetime`(입력 형식 여럿 → 정규형) · `LiveEditor`(편집 중인 셀 **한 곳**의 실제 `TextBox`) · `keymap`(엑셀식 키 → 동작) }. 다른 프로그램(파일 목록 · 설정 표 · 접속 목록)은 자기 그리드에 같은 부품을 꽂는다 — 21 §3-2 "그리는 것과 살아 있는 것을 나눈다"의 구현.

---

## 1. 층 구조

```
┌ nexa-ctl::gridedit (의존 = nexa-ctl 안 · DBMS·SQL·Value 모름 · 값 = Option<String>)
│  spec.rs      CellKind{Text,Number,Bool,Date,Time,DateTime,Binary,Other} · CellSpec{kind,max_len,nullable,default,read_only,name}
│               validate(input) -> Result<Option<String>(정규형), EditError>
│  changeset.rs RowRef{Existing(i),Inserted(k)} · RowStatus{Clean,Modified,Inserted,Deleted}
│               ChangeSet{edits,deleted,inserted,undo,redo} · set_cell/cell/delete_row/insert_row/duplicate_row/undo/redo/clear
│               layout(n_existing) -> &[RowRef]  (표시 순서 · 복제 행 = 원본 바로 아래 · 세대 캐시)
│  paste.rs     parse_matrix(text) -> Vec<Vec<String>>  (TSV · 따옴표 셀 · 셀 안 줄바꿈 · CRLF)
│               apply(cs, anchor, matrix, opts, specs) -> PasteReport{set,added,rejected}  (자동 확장 · 검증)
│  datetime.rs  parse(kind, s) -> Option<String>  ("2026-9-26" · "20260926" · "2026/09/26 14:05" · "T" · "now"/"today" 토큰)
│  live.rs      LiveEditor{tb: TextBox, cell, spec} · begin/paint/on_event -> LiveEvent{Commit(text, Move), Cancel, None}
│  keymap.rs    EditKey → EditAction (F2·Enter·Tab·Esc·Delete·⌘D·⌘C·⌘V·⌘Z·⌘0 · 방향키)  — OS 관례는 호스트가 수식키를 넘김
└──────────────────────────────────────────────────────────────────────────────────────
┌ nexa-sql (어댑터 · 정책)
│  grid.rs      편집 모드 · 셀 덧그리기(색·취선) · LiveEditor 배치 · 키/메뉴 → gridedit 동작 · 붙여넣기 → paste::apply
│  gridedit_adapter.rs  Value ↔ Option<String>(표시 문자열 = 41 규칙 · NULL) · Column+MetaStore → CellSpec
│  editable.rs  편집 가능 판정(출처 문장 단일 테이블 · 키 = PK/UK → 물리 ROWID → 전체 열 D-198) · 읽기 전용 이유
│  sqlgen.rs    ChangeSet → 문장 목록(DELETE→UPDATE→INSERT · 바인드 · 방언 Caps · 날짜 진짜 바인드) · 미리보기 텍스트
│  apply        gate_open → 한 트랜잭션 → 영향 행 수 검사 → 커밋/롤백 UX → 재조회/로컬 반영
│  cellview_win.rs  값 보기 창(텍스트 · 16진수 · 이미지 · 저장 · CLOB 편집) — LOB
```

의존 방향은 아래로만: `gridedit` → `nexa-ctl`(TextBox·DrawCtx·토큰). nexa-sql은 `gridedit`를 쓰되 거꾸로 알려 주지 않는다(DR-7 · 30 §1-2 포트+어댑터).

### 1-1. 지금 코드에서 이어 받을 자리(09-26 조사 · 재발명 금지)

| 있는 것 | 위치 | 어떻게 쓰나 |
|---|---|---|
| 편집 툴바 `tb_edit`(`row.add` `row.del` `row.dup` `row.save` `row.cancel` · 전부 `.disabled()` · `footer_event`의 허용 id가 빈 슬라이스) | `grid.rs` 235·358·1047 · i18n `TipRow*` | 그대로 살려 배선(활성 = 편집 가능 판정 + ChangeSet 상태) |
| 선택 모델 = **표시 좌표** `regions`/`sel_cur`/`sel_anchor` · `region_index()` = 원본 (행, 열) | `grid.rs` 147~304 · 1650 | 편집 앵커 = `sel_cur` → `row_order`/`col_order`로 원본 좌표 · 붙여넣기 앵커도 같은 길 |
| 셀 그리기 `cell_text(v, null)` · 숫자 우측 정렬 · NULL 흐림 | `grid.rs` 2805~2865 · 3278 | `ChangeSet.cell(row,col)` 덧그리기 = 값 대체 + 배경/띠/취선 · `Value::Bytes` = `<n bytes>` 유지 |
| 호스트 훅 `after_grid_event()`(복사·SQL·페치·새로고침·보기 요청 pull) | `main.rs` 6274 · 4 호출처 | `take_edit_request()` 추가 = 값 보기 창·SQL 미리보기·적용·행 재조회 |
| 결과 출처 `source_sql`·`countable`(질의 1문장) · `set_result_origin` | `grid.rs` 536·652 · `main.rs` 12882 | 편집 가능 판정의 입력 |
| 테이블 추정 `guess_table`·`split_table` · alias 분해 `alias_table` · 분류 `classify_sql` | `nsql-io/sqlgen.rs` 146·181 · `nsql-script/intel.rs` 655 · `split.rs` 416 | `editable.rs`의 단일 테이블 판정(JOIN/GROUP/DISTINCT/집합/서브쿼리 FROM 거부는 **새로** 쓴다) |
| 키 흐름 `begin_sql_copy`→`Cmd::Keys`→`ConnOutcome::Keys`→`key_cache` · `choose_key`(41 D-62~66) | `main.rs` 6908~6960 · `worker.rs` 42 · `nsql-io/sqlgen.rs` 111 | 편집 키 = 같은 캐시 · 없으면 물리 키 열 |
| 컬럼 메타 = `MetaStore` `Snapshot::columns(id)` → `ColEntry{data_type, nullable, default, key}` · 채움 = `explorer.rs` `Req::ColumnsMeta`/`meta_set_columns` · 카탈로그 `columns`/`keys`/`table_detail` | `nsql-run/meta.rs` 103·1117 · `explorer.rs` 228·2411 · `nsql-catalog/lib.rs` 1706·899·1229 | `CellSpec` 원천(길이는 `data_type` 문자열 안 `VARCHAR2(50)` → 파싱) · 없으면 urgent 요청 뒤 채움 |
| 실행 = `Session::execute(&ExecRequest{sql, params: Vec<BindParam{name,value,ty,direction}>})` · `Caps.tx_begin`/`server_autocommit`/`marker` | `nsql-core/lib.rs` 339~350·1077 · `caps.rs` 80 | `SqlGen` 출력 = `Vec<ExecRequest>` · 워커에 **새 `Cmd::Apply{key, stmts, …}`**(지금은 바인드 실행 명령이 없다 · `Cmd::Keys`가 소형 왕복의 선례) |
| 통제 `gate_open` · `Sess::blocked` · PROD `prod_confirm_needed` · 트랜잭션 정책 `tx_guard_step` | `main.rs` 5080 · `sessions.rs` 230·785·724 | 적용 전 게이트 · 확인 · 잠금 방지 |
| `Value{Null,Int,Float,Decimal,Str,Bool,Bytes,Cursor}` · `Column{name,type_name}`만 | `nsql-core/lib.rs` 266·361 | 날짜는 `Str`로 온다 → `CellKind`는 `type_name`+메타로 판정 · 바인드 타입은 `VarType`으로(새 Value 변형 없음) |
| `ResultData` 세그먼트 = `Arc<Vec<Vec<Value>>>`(변환 스레드와 공유) | `nsql-core/lib.rs` 908 | **제자리 수정 금지** → ChangeSet 덧그리기(77 결정 그대로) |
| 모달 창 틀 `sqlprev_win.rs`(새로고침·저장·편집기로·복사·닫기 · SQL 하이라이트 상자) · `input_win.rs` | 614줄 · 653줄 | SQL 미리보기 창 = 그대로 재사용(제목·본문만) · 값 보기 창 = 같은 골격 + 탭(텍스트/16진수/이미지) |
| 키 = `nexa_ctl::Key`에 F2 없음 · 본문 더블클릭 감지 없음 · `Char` 미처리 | `event.rs` 12 · `grid.rs` 2285 | F2·⌘D·⌘0 = 키맵 명령 id(`keymap.rs` 1176 `f2`)로 호스트가 그리드에 전달 · 더블클릭 = 400 ms 같은 셀(헤더 경계 선례 `grid.rs` 2543) · 타이핑 = `Char` → 편집 진입 |

없는 것(새로 만든다): `ChangeSet` · `SqlGen`(편집용) · 단일 테이블 판정 · 값 보기 창 · 설정 `grid.edit*` · 워커 바인드 실행 명령 · 그리드 `Char`/더블클릭 처리.

---

## 2. 셀 명세 `CellSpec` — 타입 · 길이 · NULL · 기본값

| 필드 | 원천(nexa-sql) | 편집기에서 하는 일 |
|---|---|---|
| `kind` | 결과 `Column` 타입 이름 → 분류(숫자·문자·날짜·시각·일시·이진·그 밖) · 모르면 `Text` | 숫자 = 숫자만(부호·소수점·지수) · 날짜류 = §4 해석 · Bool = `true/false/1/0/Y/N` · Binary = 인라인 편집 없음(값 보기 창) |
| `max_len` | `MetaStore` 컬럼 길이(문자열 · CHAR/VARCHAR n) · 없으면 None | 넘치면 커밋 거부 + 안내 "n/max" · 편집 중 상태줄에 `12/50` |
| `nullable` | MetaStore `NOT NULL` | 빈 값 커밋 = NULL이면 거부(NOT NULL) · 빈 문자열은 **`grid.edit_empty`**(설정 · 기본 = NULL · 대안 = 빈 문자열) |
| `default` | MetaStore 기본값 식 | 새 행(추가·복제)에서 값을 비우면 `DEFAULT` 키워드로 INSERT(직접 값 넣지 않음 · 서버 몫) · 표시는 흐린 `<default>` |
| `read_only` | 편집 불가 열(계산 열 · 물리 키 열 · ROWID · 편집 불가 판정) | 진입 거부 + 이유 |

검증은 부품이 하고 **정규형 문자열**을 돌려준다(숫자 = 앞뒤 공백 제거 · 날짜류 = ISO). DBMS 리터럴/바인드 변환은 `sqlgen`.

---

## 3. 변경 집합 `ChangeSet` — 세트는 그대로, 덧그린다(DR-33)

| 항목 | 설계 |
|---|---|
| 기존 행 수정 | `edits[(row, col)] = new`(원래 값은 세트에 있으므로 저장 안 함) · 원래 값과 같아지면 항목 제거(= Clean) |
| 삭제 | `deleted{row}` 토글 · 표시 = 취선 + 흐림 · 삭제 행의 셀 편집은 거부 |
| 추가 | `inserted[k] = {cells: Vec<Option<String>>, after: Option<row>}` · **복제** = 원본 셀 복사(키 열·`read_only` 열은 비움) · `after` = 원본 아래 표시 |
| 표시 순서 | `layout(n)` = 기존 행 사이에 `after` 삽입 행을 끼운 `RowRef` 배열 · 삽입이 0이면 배열 없이 직접 매핑(큰 세트 비용 0) · 세대 캐시 |
| 되돌리기 | 자체 `Op` 스택(Set·Delete·Insert·Remove · 붙여넣기 = 묶음) · ⌘Z/⌘⇧Z · 편집기 본문 되돌리기와 독립 |
| 크기 | 셀 수정 = (usize,usize)→Option<String> · 10만 행 세트에서도 바뀐 것만 |

---

## 4. 날짜 · 시간 입력(사용자 "입력 방법")

| 입력 | 해석(정규형) |
|---|---|
| `2026-09-26` · `2026/9/26` · `2026.09.26` · `20260926` | `2026-09-26` |
| 위 + ` 14:05` · ` 14:05:07` · ` 14:05:07.123` · `T14:05` | `2026-09-26 14:05:07.123`(초 없으면 `:00` · 소수 있는 만큼) |
| `14:05` · `140507` (Time 열) | `14:05:00` · `14:05:07` |
| `now` · `today` · `sysdate`(대소문자 무관) | 커밋 시 부품이 **토큰 그대로** 돌려주고 `sqlgen`이 방언 함수로(`SYSTIMESTAMP` · `GETDATE()` · `now()` · `CURRENT_TIMESTAMP`) |
| 그 밖 | 거부 + 안내(정규형 예시) |

표시(편집 진입 시 상자에 넣는 값) = 그리드 표시 문자열(41 규칙 · 이미 ISO) → 사용자가 부분만 고쳐도 된다. 서버로 갈 때는 **바인드 파라미터(진짜 날짜 타입 · T-151)** — 문자열 리터럴이 아니다(NLS/지역 설정 무관).

### 4-1. "지금" 넣기(사용자 10-13 "날짜 셀에 지금 일자·시간·일시·타임스탬프" · 조사 = §부록 A · 사용자 "추천대로 우선 구현")

| 입력 | 결과 |
|---|---|
| **Ctrl+;**(`grid.edit.now_date`) | 열 종류대로 지금 — Date = `YYYY-MM-DD` · Time = `HH:MM:SS` · DateTime/Timestamp = 일시 + **열 정밀도만큼 소수 초**(TIMESTAMP(3) = `.fff` · (6) = `.ffffff`) |
| **Ctrl+Shift+;**(`grid.edit.now_time`) | 지금 시간 · 편집 중 글이 날짜만이면 뒤에 붙임(엑셀식) · 편집 밖 일시 셀 = **날짜 유지 + 지금 시간**(머리 10자 `YYYY-MM-DD`) · **Date 열 = 날짜**(시간 글은 검증에서 거부되므로) |
| 우클릭 **지금으로 ▸** | 날짜 · 시간 · 일시 · 타임스탬프(소수 초) · 서버 시각(`now` 토큰 → 커밋 때 방언 함수) — 날짜류 열에서만 활성(글 열 = 흐림) |
| 값 창(Shift+Enter) | 본문에서 Ctrl+; / Ctrl+Shift+;(= `:`) · 본문 우클릭 ▸ 지금으로 ▸ 5항목(`TextBox::set_menu_extras` · `EditCtxAction::Custom("now:*")`) · 값 상태·편집 가능일 때(`ValueReq.now_kind/now_prec`) |

- 값 = **클라이언트 로컬 시각 글자**(편집 중 = 상자 글 교체 · 아니면 셀 값 = 검증 경로) · 서버 시계가 필요하면 "서버 시각" = `now` 토큰 · 순수 함수 `now_text`/`type_precision` + 단위 시험 · 셀 편집기 열린 중에도 키가 통함(event_loop 예외).
- 열 종류 판정 = 편집 명세 형식 → 없으면 **선언 타입 이름 폴백**(`now_kind_at`) · ⚠ SQLite는 편집 명세가 늘 Text라 폴백이 필수인데 1차·2차 빌드는 SQLite 드라이버가 `type_name`을 빈 문자열로 돌려 네 열 모두 일시가 들어갔음 → rusqlite `column_decltype` 기능 + `Column.type_name = 선언 타입`(d=DATE · ts=TIMESTAMP(6))으로 정정(협업 V1 10-13).
- ✅ **12-10 편집기 "지금 넣기"(T-331 · D-590 ④ · 35545a66)** = 편집 메뉴 **Insert Now ▸** · 팔레트 네 명령(`edit.insert_now_date` · `_time` · `_datetime` · `_ts`) — 캐럿(선택이면 선택을 바꿈 · 다중 캐럿 = 모두)에 지금 일자 · 시간 · 일시 · 타임스탬프(소수 3자리)를 **방언별 리터럴**로(Oracle `DATE '…'` · `'HH:MM:SS'` · `TO_DATE('… …', 'YYYY-MM-DD HH24:MI:SS')` · `TIMESTAMP '….fff'` / SQL Server `CAST('…' AS date | time(0) | datetime2(0) | datetime2(3))` / PostgreSQL · MySQL · DuckDB `DATE | TIME | TIMESTAMP '…'` / SQLite 따옴표 글 / Db2 · ClickHouse · Access 각 꼴) · 방언 = 접속 중이면 세션 · 아니면 마지막 접속 대상(`sessions::error_dialect`) · 되돌리기 한 단계 · V1 `insert-now` 43/0(실서버 Oracle · SQL Server · PG에서 실제 실행 ✓ · [journal 12-10 §3](journal/2026-12-10.md)). 종전 남은 것 = 편집기 "지금 ▾" 버튼(T-331) · ~~SQLite 선언 타입으로 열 머리 배지 재검토(T-332)~~ → ✅ 11-21 닫음(드라이버 `type_name` = decltype · `type_badge` · `from_type_name`이 이미 선언 타입을 씀 · 위 "SQLite 편집 명세가 늘 Text" 서술은 10-13 전 · D-488 ⑦).
- V1(협업 10-13 · Debug 02:10): SQLite `t(d DATE, tm TIME, dt DATETIME, ts TIMESTAMP(6))` = `2026-10-13` · `02:10:51` · `2026-10-13 02:10:52.246` · `2026-10-13 02:10:52.641000` ✓ · d `now_time` = `2026-10-13` ✓ · dt 편집 밖 `now_time` = `2020-01-01 02:04:44` ✓ · Oracle 임시 표 `NSQLT_NOW`(D DATE · TS(6) · TS3) = D 일시 · TS `.244000` · TS3 `.841` ✓ · `now:server` = 셀 `now` ✓ · 글 열 메뉴 흐림 ✓ · 값 창 우클릭 메뉴는 별도 창이라 자동 시험 밖(사용자 실기).

---

## 5. 대량 타입(LOB) — 보기 우선

| 타입 | 인라인 셀 | 값 보기 창 `cellview_win.rs` |
|---|---|---|
| CLOB/TEXT/NCLOB/`text`/`nvarchar(max)` | 잘린 표시(그리드 지연 변환 43) · 더블클릭 = **값 보기 창** | 텍스트 탭(줄 바꿈 · 검색 · 편집 → 커밋 = ChangeSet 셀) |
| BLOB/BYTEA/`varbinary(max)`/RAW | `<BLOB n bytes>` 표시 · 편집 없음 | 16진수 덤프 탭(오프셋 · 16바이트/줄 · 문자 열) · 이미지 감지(PNG/JPEG/GIF/BMP 시그니처 → 미리보기) · **파일로 저장** · 파일에서 넣기(2차) |
| XML/JSON | 텍스트 + 정리(pretty) 버튼 | 텍스트 탭 |
| 페치 규칙 | 결과 세트에 LOB 본문이 이미 있으면 그대로 · 없으면(드라이버가 잘라 옴) 키로 **그 셀만 재조회**(`SELECT col FROM t WHERE 키`) · 상한 `grid.lob_view_max_mb`(기본 16) |

값 보기 창은 모델리스(메모리 창 규칙 · 80) · 편집기 탭과 같은 고정폭 상자(`preview_box`) · 읽기 전용이면 §214 규칙(잘라내기/붙여넣기 흐림 · 조합 차단).

### 5-1. 구현(09-26 · journal §236 · 사용자 "LOB 관련 기능 개발 전체")

| 조각 | 자리 | 내용 |
|---|---|---|
| 값 창 | `sqlprev_win.rs` **값 모드**(`open_value` · SQL Preview 창 골격 재사용 = 창 코드 복사 0) | 제목 `Value — 열` · 보기 = **Text**(편집 가능 셀이면 편집 · "셀에 반영" = `Grid::set_cell_value` → ChangeSet · 저장은 ✓ 적용) / **Hex**(`grid::hex_dump` · `grid.lob_view_max_mb` 넘으면 앞부분만 + 안내) / **Image**(PNG(Adam7 포함)·JPEG(기저 · nexa-gfx `jpeg.rs` · §242)·BMP·GIF = nexa-gfx `image::decode` · 비율 유지 맞춤 · 안내 줄 `PNG 640×480 · n bytes` · 프로그레시브 JPEG/WebP = 판별만 + "파일로 저장해 보세요") · 버튼 = Hex · Image · 셀에 반영 · 파일에서 넣기… · 파일로 저장… · 복사 · 닫기(상황별) · 기본 파일 이름 `열_행.확장자`(형식 판별) |
| 그리드 | `EditRequest::ViewCell(ValueReq{row, col, name, text, bytes, editable, binary})` · `set_cell_value(row, col, Option<String>)`(명세 검증) · `set_cell_bytes(row, col, bytes, label)` | 이진 값은 `GridEdit.blobs`(셀 → (라벨, 바이트)) · 셀 글 = `<파일 · n bytes>` 라벨 · 적용/되돌리기/제자리 갱신 때 비움 · 값 창은 파일에서 넣은 이진을 우선 보여 준다 |
| 생성 | `GenInput.blobs` · `blob_of`(셀 글이 라벨과 같을 때만 → `Value::Bytes` + **`VarType::Blob`**) · 4,000자 넘는 글 = **`VarType::Clob`** | 드라이버: Oracle `BLOB`/`CLOB` 바인드(`OracleType::BLOB`) · SQL Server `VARBINARY(MAX)`/`NVARCHAR(MAX)` 선언 · PG bytea 이진 · SQLite Blob |
| 호스트 | `FilePurpose::CellValue` — 저장 = `value_bytes()`(이진 그대로 · 글은 UTF-8) · 열기 = `cell_load_file`(이진 열/UTF-8 아님 = 바이트 · 아니면 글) → 그리드 + 창 둘 다 갱신 | 설정 `grid.lob_view_max_mb`(16) · `grid.lob_image_preview`(on) · 기동 명령 `cellview.open:<행>;<열>` · `cellview.mode:` · `cellview.dump:` · `cellview.save:` · `grid.edit.load:<행>;<열>;<파일>` |
| 시험 | nexa-gfx 디코더 10(inflate 4 · image 6) · grid `blob_cell_binds_bytes_and_text_replaces_it` · gridedit_sql `datetime_bind_type_by_dialect` · **E2E ⑩**(PNG 값 창 `mode=Image kind=PNG 3x2` · 저장 = 원본 동일 · Hex 전환 · BMP 파일 넣기 → 서버 BLOB 70 bytes `424D` · 5,000자 글 → 서버 5000) | 페치 규칙의 "잘라 온 LOB 재조회"는 우리 드라이버가 본문 전체를 가져와 해당 없음(상한은 창 표시에만) |

남음 = CLOB 편집 상자의 큰 파일 모드(59) · 이미지 확대/축소·저장 형식 변환. ✅ 프로그레시브 JPEG(12-30 · T-237 · nexa-ui 12cb870 · nexa-sql 879599f8 — SOF2 를 거절하지 않고 푼다 = 스캔 여러 번을 계수 버퍼에 쌓아 끝에 IDCT · DC 첫/정제 · AC 첫/정제 · EOB 런 · 비인터리브 스캔 · DRI · 기저 경로는 그대로 · 시험 = 같은 그림의 기저/프로그레시브 쌍 다섯이 픽셀 단위로 같음 · 장면 `cellview-jpeg`) · 기저는 §242 자체 디코더 ✅ · Adam7 ✅.

### 5-2. 값 보기 바로 열기 = Shift+Enter · Shift+더블클릭(10-12 · 사용자 결정 · 121차)

- 동작 = 선택 셀의 값 창(§5-1)을 편집 진입 없이 바로 연다 · **편집 켬/읽기 전용과 무관**(키 경로 = nexa-ui `gridedit/keymap.rs` Shift+Enter → `EditAction::ViewValue` · 마우스 = `grid.rs` MouseDown Shift+더블클릭 400 ms 판정 `view_click`). 더블클릭(Shift 없음)·Enter·F2 = 종전대로 편집 진입.
- 업계 조사(공식 문서 · 10-12 협업):

| 제품 | 셀 편집 시작 | 값 뷰어·별도 편집기 | Ctrl/Shift/Alt+클릭 | 출처 |
|---|---|---|---|---|
| DBeaver | 더블클릭 · Enter "inline editor" | **Shift+Enter** "Edit cell value in separate dialog/editor" · 도구줄 Edit cell · CLOB/BLOB = 새 탭 | 문서 없음 | dbeaver.com/docs/dbeaver/Shortcuts/ · …/Data-Viewing-and-Editing/ |
| DataGrip | 더블클릭 · Enter(구판 F2) | **Shift+Enter** "Open in Value Editor"(구판 2021.2 = "Maximize") | 행 머리 Ctrl+클릭 다중 | jetbrains.com/help/datagrip/cells.html · …/2021.2/cells.html |
| Navicat | 클릭 뒤 타이핑 | **Ctrl+Enter** "Edit Data with Opening Editor" · Text/Hex/Image 보조 편집기 | Ctrl+클릭 개별 · Shift+클릭 범위 | navicat_en.pdf(Hot Keys) |
| TablePlus | 더블클릭 | Quick Look = 우클릭 · **가운데 버튼 클릭** · Space = 행 상세 | **⌥+클릭 = quick edit 메뉴** | docs.tableplus.com |
| HeidiSQL | F2 · 길게 클릭 | 문서 없음 | 문서 없음 | heidisql.com/help.php |
| SSMS | 결과 그리드 편집 불가(Edit Top 200 · F2) | 없음 · Ctrl+0 = NULL | 문서 없음 | learn.microsoft.com/ssms |
| SQL Developer · PL/SQL Developer · Toad | 더블클릭/직접 | 셀 "…" 버튼(PL/SQL Dev 외부 앱 연결 시 Ctrl+클릭 = 내부 LDE · Toad 우클릭 Popup Editor) · 키 없음 | 문서 없음 | docs.oracle.com · allroundautomations 포럼(추정) · Quest KB(추정) |
| Excel(기준) | F2 · 더블클릭 · 타이핑 | Alt+Enter 셀 안 줄 바꿈 · Ctrl+Shift+U 수식 줄 · Ctrl+Enter 범위 채우기 | Ctrl+클릭 추가 · Shift+클릭 범위 | support.microsoft.com |

- 관찰 = **조합키+더블클릭은 어느 제품도 문서화 안 함** · 별도 값 편집기 공통 키 = Shift+Enter(DBeaver·DataGrip) · Ctrl/Shift+클릭은 선택(개별/범위)에 쓰이는 것이 업계 공통 → Shift+더블클릭은 첫 클릭이 범위 선택과 겹칠 수 있음(우리 판정은 같은 셀 400 ms 두 번).

### 5-3. NULL · 빈 문자열 구분(사용자 10-12 · 확정 = 값 창 3택 + 그리드 표식)

- **값 창 3택**: 편집 가능한 글 셀(`can_pick`)이면 **[NULL] [빈 문자열] [값]** 버튼 · NULL/빈 문자열 상태 = 본문 비움·읽기 전용 + 안내 줄("NULL - 값이 없습니다…" · "빈 문자열(길이 0) - NULL과 다릅니다…") · **[셀에 반영] = 고른 상태대로**(`ApplyCell.null`) · `ValueReq.is_null/empty_is_null` · 읽기 전용 결과 = 버튼·안내 없음(설계).
- **Oracle**(`empty_is_null` = **방언 == Oracle** · 빈 문자열을 NULL로 저장) = [빈 문자열] 버튼 없음 + 안내 "이 DBMS는 빈 문자열을 NULL로 저장합니다(Oracle) - 빈 문자열 상태가 없습니다." · 우클릭 "빈 문자열로" 숨김. ⚠ 1차 구현은 `empty_is_null`을 설정 `grid.edit_empty`(Delete 비움 = NULL · 전 DBMS 기본)로 계산해 SQLite에도 Oracle 안내가 뜨고 메뉴가 빠졌음 → 방언 기준으로 정정(협업 V1 10-13).
- **그리드 표식**: NULL = `grid.null_text`(기본 `NULL` 흐림) · **빈 문자열 = 설정 `grid.empty_text`(기본 `''` 흐림 · 그리기만 · 복사·텍스트 보기는 빈 채로)**.
- ★ **복사의 NULL(11-19 · 사용자 · ac394ae3)** = 설정 `grid.copy_null`(blank 기본 · shown · null · `Grid::render_copy` · `CopyNull`) — 그리드 셀 복사(TSV · 머리글 · CSV · 텍스트 · Markdown)만 · SQL·JSON 복사 · 텍스트 보기 복사는 그대로 · 편집 붙여넣기의 NULL 판정(`text == grid.null_text`)과는 별개.
- **우클릭 "빈 문자열로"** = 설정 `grid.edit_empty`와 무관하게 `''`를 넣는 전용 동작(`EditAction::SetEmpty` · nexa-ui keymap `grid.edit.set_empty` · `clear_selected_cells_with`) · Oracle 숨김.
- 자체 시험 = 기동 명령 `cellview.null:<null|empty|value>` · `cellview.dump`의 `null=` 칸.
- **값 창 UI(사용자 10-13)** = NULL/빈 문자열/값은 **라디오 한 줄(버튼 줄 위)** · 버튼 순서 = 파일에서 넣기 · 파일로 저장 · 복사 · 셀에 반영 · 닫기 · nexa-ctl `RadioGroup` 가로 모드(`set_horizontal` · 항목별 폭 `set_horizontal_widths` = 글리프+간격+라벨+여백 16 → 언어와 무관하게 간격 같음 · Oracle = 2항목) · `SqlPrevAction::Nullness` 변형 제거.
- V1(협업 10-13): SQLite `t(id, n NULL, e '', v 'x')` = n `null=Null` · e `null=Empty` · v `null=Value · note 빈` · 3택 전환 ✓ · "빈 문자열로" → v 셀 `''` 표식 · `수정 1` ✓ · Oracle 임시 표 `NSQLT_NB` = note Oracle 안내 · 메뉴 "NULL로"만 ✓(표 삭제 확인).

---

## 6. 엑셀식 상호작용(키 · 마우스 · 클립보드)

| 동작 | 키/마우스 | 규칙 |
|---|---|---|
| 편집 진입 | F2 · Enter · 더블클릭 · **글자 타이핑**(기존 값 대체 · 엑셀) | `CellSpec.read_only`/삭제 행/편집 불가 결과면 상태줄 이유 |
| 커밋 · 이동 | Enter = 커밋 + ↓ · Tab = 커밋 + → · ⇧Tab = ← · 클릭 다른 셀 = 커밋 | 검증 실패 = 상자에 남고 붉은 테두리 + 안내 · Esc = 취소 |
| NULL | ⌘0(맥) / Ctrl+0 · 우클릭 ▸ Set NULL | nullable 아니면 거부 |
| 삭제 키 | Delete = 선택 셀 **비움**(NULL 또는 빈 문자열 `grid.edit_empty`) · ⌘⌫ = 행 삭제 토글 | 엑셀 = 내용 지움 · 행 삭제는 명시 키/메뉴 |
| 한 줄 복제 | ⌘D · 우클릭 ▸ Duplicate row | 원본 아래 새 행 · 키 열 비움(자동 증가/DEFAULT) |
| 행 추가 | ⌘⇧N · 툴바 `+` · 우클릭 ▸ Insert row | 맨 아래(또는 선택 아래) · 기본값 열 = `<default>` |
| 복사 | ⌘C = 선택 셀/영역 TSV(41 규칙 · 지금 있음) | 줄 복사 = 행 선택 ⌘C |
| 값 보기 | **Shift+Enter** · **Shift+더블클릭**(10-12 · §5-2) | 편집 켬/읽기 전용 무관 · 값 창(§5-1) |
| 열 머리 끌기(10-12) | 열 머리 누른 채 끌기 | 헤더 안 = 열 이동 미리보기 · **조건 바 위·그리드 밖 = 보류**(열 순서는 시작 때로 · 커서 옆 열 이름 칩) · 헤더로 돌아오면 미리보기 복귀 · **편집기 위에서 놓기 = 인용한 열 이름 삽입**(놓을 자리 캐럿 선 · `editor.quote_idents`) · 조건 바 위에서 놓기 = 종전 `grid.cond_drop_template` · **필터·찾기 상자에 놓기(10-13)** = 객체/프로젝트/북마크/아웃라인/확장 패널의 필터 상자 + 찾기/바꾸기 상자 → 상자 강조 테두리 · 캐럿 자리에 인용 열 이름(`FilterBar::drop_box_at/drop_insert` · 공용 `drop_into_textbox` · 호스트 `col_drop_box` · 찾기 바는 편집기 위 오버레이라 상자 판정을 편집기보다 먼저) |
| 붙여넣기 | ⌘V = 앵커 셀부터 행렬 채움 · **아래로 부족하면 행 자동 추가** · 오른쪽으로 넘치면 잘라 내고 안내 | 여러 줄 · 셀 안 줄바꿈(따옴표) · 검증 실패 셀 = 건너뛰고 `PasteReport.rejected` 안내 · 한 묶음 되돌리기 |
| 채우기 | ⌘↩(2차) 선택 영역을 첫 셀 값으로 | 2차 |
| 적용 · 취소 | ✓(툴바) / ⌘S(편집 모드) · ✗ = 전부 되돌림 | 미리보기(생성 SQL) → 실행 |

셀 표시(§221 보충): 수정 셀 = **글자색 `warn` + 굵게**(배경 6 %) · 행 띠 = 추가 초록 · 수정 강조색 · 삭제 빨강 · 삭제 = 취선·흐림 · 검증 실패 = 붉은 테두리 · 적용 실패 행 = 붉은 배경. 상태줄 = `편집 3 · 추가 1 · 삭제 0` + 편집 가능 여부/이유.

---

## 7. 편집 가능 판정 · SQL 생성 · 적용(77 §2-3 그대로 · 세부)

| 단계 | 설계 |
|---|---|
| 판정 | 출처 문장(`Grid.source`)이 **단일 테이블 SELECT**(nsql-script 분해 · JOIN/GROUP/DISTINCT/집합/서브쿼리 FROM 없음) → 테이블 `ObjectRef` → `MetaStore` 컬럼·PK/UK. 키 없음 = 물리 키 열(Oracle `ROWID` · PG `ctid` · SQLite `rowid` · MSSQL `%%physloc%%`)을 **숨은 열로 재조회**(`Requery`) → 그것도 안 되면 D-198(전체 열 = 값 · 1행 확인). 뷰·집계·PROD(`tx.prod_*`)는 읽기 전용 + 이유 |
| 운영 해제(10-15 · 127차) | 운영(PRD) 접속 = 편집 차단 그대로 · **유형을 PRD 밖으로 바꾸면 재실행 없이 즉시 편집 가능**(`Grid::set_prod` 값이 바뀌면 열린 결과를 `edit_prepare`로 다시 판정 · 미저장 편집이 있으면 다음 판정 때) · 반대로 PRD로 바꾸면 즉시 읽기 전용 · 경로 = `announce_env_change`(61 §1-12) |
| 혼합 `열, A.*`(10-28 · 150차) | 선택 목록에 `*`(또는 `A.*`)와 열 이름이 섞이면 **읽기 전용 `MixedStar`** — 상태줄 "읽기 전용: 선택 항목에 *와 열 이름이 섞여 있습니다 - * 하나만 쓰거나 열을 모두 적으세요"(종전 = "식·별칭이 있습니다"로 잘못 안내) · `A.*` 단독은 편집 가능 · 혼합을 편집 가능으로 여는 것은 `EditTarget`(star + cols)·숨은 열 주입 매핑을 바꿔야 해서 보류(§14 데이터 보호 불변식 우선) |
| `SqlGen` | 순서 DELETE → UPDATE → INSERT · 식별자 인용 = 방언 · 값 = **바인드**(`?`/`:n`/`@pn`/`$n` = `Caps`) · NULL 비교 = `IS NULL` · 날짜 = 날짜 바인드 · `now` 토큰 = 방언 함수 · 새 행 빈 셀 = `DEFAULT`(지원 방언) 또는 열 생략 · **미리보기** = 바인드 값을 리터럴로 치환한 읽기용 텍스트(41 규칙) + 실제 실행은 바인드 |
| 적용 | `gate_open` → 트랜잭션 시작(수동 모드면 이미 열린 것에 이어 감) → 문장 순서 실행 → 각 문장 **영향 행 수 = 1** 검사(`grid.edit_strict` · 0/2+ = 그 문장부터 중단 + 셀 표시 + 롤백 제안) → 자동 커밋 모드면 커밋 · 수동이면 34 UX(Commit/Rollback 배지) → 성공 = `grid.edit_refresh`(재조회 · 기본) 또는 로컬 반영(추가 행의 서버 생성 값은 재조회만 정확) |
| 안전 | PROD 확인(`run.prod_confirm`) · 잠금 방지 56(수동 커밋 열어 둔 채 방치 경고) · 로그 48(생성 문장 · 영향 행 수) · 트랜잭션 로그 44 |

---

## 8. 설정 · 명령 id · 부하원

| 종류 | 항목 |
|---|---|
| 설정 `grid.*` | `edit`(편집 허용 · on) · `edit_empty`(null/empty) · `edit_strict`(on) · `edit_refresh`(requery/local) · `edit_dup_keys`(복제 시 키 열 비움 · on) · `lob_view_max_mb`(16) · `paste_max_rows`(10,000 · 초과 = 안내) · `edit_confirm_rows`(적용 전 확인 문장 수 상한 · 50) |
| 명령 `grid.*` | `grid.edit.begin` · `commit_cell` · `cancel` · `set_null` · `dup_row` · `insert_row` · `delete_row` · `paste` · `apply` · `revert` · `preview_sql` · `view_value` — 팔레트·메뉴·키 같은 id |
| 부하원(39 §3) | LOB 재조회 = 세션 왕복(gate) · 값 보기 창 = 열려 있을 때만 · 붙여넣기 상한 |
| i18n | 전부 `Msg`(안내 · 메뉴 · 상태줄) |

---

## 9. 구현 단계

| 단계 | 내용 | 시험 |
|---|---|---|
| **E-1** nexa-ctl `gridedit` 부품 | spec · changeset · paste · datetime · keymap(순수) · live(TextBox 래핑) | 단위 시험(검증 · 되돌리기 · 행렬 해석 · 자동 확장 · 날짜 24형식 · 레이아웃) |
| **E-2** nexa-sql 어댑터 | `Value`↔문자열 · `Column`+MetaStore → `CellSpec` · 편집 가능 판정(`editable.rs`) | 순수 함수 시험 · 4 방언 판정 표 |
| **E-3** 그리드 UI | 편집 모드 · 덧그리기 · LiveEditor 배치/스크롤 이탈 · 키·메뉴 · 복제/추가/삭제 · 붙여넣기 자동 확장 · 상태줄 | 격리 기동 명령(`grid.edit:<r>,<c>,<text>` · `grid.dump`) 캡처 |
| **E-4** `SqlGen` + 미리보기 + 적용 | 4 방언 문장 · 바인드 · 영향 행 수 · 트랜잭션 · 재조회 | 방언별 골든 · 실서버 임시 테이블(`NSQLT_*` · 61 §2-4 ⑤) |
| **E-5** LOB 값 보기 창 | 텍스트/16진수/이미지 · 저장 · CLOB 편집 | 격리 캡처 |
| **E-6** 문서·확인표 | 87 갱신 · 위키 사용법 · U-* · 성능(편집 모드 페인트 예산 26 §5) | `win-func-check` 시나리오 |

결정 대기: **D-210** 빈 문자열 커밋의 기본 = NULL(`grid.edit_empty`) · **D-211** 복제 행의 키 열 = 비움(DEFAULT/자동 증가) vs 원본 값 복사 후 사용자 수정 · **D-212** 적용 뒤 기본 = 재조회(정확) vs 로컬 반영(빠름) · **D-213** LOB 인라인 편집 허용 범위(CLOB 텍스트만 · BLOB은 파일 넣기).

---

## 10. 구현 1차(09-26 · journal §217)

| 단계 | 들어간 것 | 위치 |
|---|---|---|
| E-1 | `nexa_ctl::gridedit`(spec · datetime · changeset · paste · keymap · live) · 시험 20 | nexa-ui 77차 `45be503` · docs/21 §3-2 |
| E-2 | `gridedit_sql.rs` = 단일 테이블 판정 `analyze`(주석·문자열 제거 골격 · JOIN/GROUP/DISTINCT/집합/서브쿼리/식 거부) · `generate`(DELETE→UPDATE→INSERT · 방언 자리 표시 `Caps.marker` · 날짜 `VarType::Date/Timestamp` 바인드 · `now`/`today` = 방언 식 · 기본값 있는 NULL 열 = 생략) · `preview_text`(리터럴 · 날짜는 `TO_DATE`/`TIMESTAMP ''`/ISO) · 시험 4 | nexa-sql |
| E-3 | `grid.rs`: `EditCfg` · `GridEdit`(ChangeSet + LiveEditor) · 행 모델 = `row_order`에 가상 index(`≥ src_len` = 추가 행) · `rebuild_row_order`(추가 행 = 원본 아래) · 페인트 덧그림(수정 셀 강조색 14 % · 새 행 초록 띠 · 삭제 취선·흐림 · 실패 행 붉은 배경) · 편집기 오버레이(`cell_rect` 추종) · Enter/타이핑/더블클릭 진입 · Delete/Backspace 비움 · Esc · Tab/Enter/↑↓ 커밋 이동 · 우클릭 메뉴 10항목 · 툴바 `row.*` 5 배선 · 붙여넣기(호스트 ⌘V → `paste_text` · 행 자동 추가) · 복사 = 덧그림 스냅숏 · 정렬은 편집 중 잠금 · 푸터에 `수정 n · 추가 m · 삭제 k` | `grid.rs` |
| E-4 | 워커 `Cmd::Apply{key, stmts, strict}` → `Runner::apply_changes`(자동 커밋 = 시작문→전부→커밋 · 실패 롤백 · 수동 = 열어 둠 + 커밋/롤백 표식) → `ConnOutcome::Applied{rep}` → 성공 = 재조회(`grid.edit_refresh`) · 실패 = 토스트 + 행 표시 · 키 = `Cmd::Keys` 캐시(41 D-66 · 결과에 모든 키 열이 있는 PK → 유니크 → 전체 열 D-198) · 세션 바쁨 = 재요청 루프 · 열 명세 = `MetaStore` 컬럼(길이·NOT NULL·기본값 · Oracle DATE = 시각) | `main.rs` `worker.rs` `nsql-run` |
| E-5 | 값 보기 = 읽기 전용 글 창(`SqlPrevWin::open_plain` · 텍스트 · 이진 = 16진수 덤프 `hex_dump`) · SQL 미리보기 = 같은 창 | `sqlprev_win.rs` |
| 설정 | `grid.edit`(on) · `grid.edit_empty`(null/empty) · `grid.edit_strict`(on) · `grid.edit_refresh`(requery/local) · `grid.paste_max_rows`(10,000) | nsql-settings |
| 자체 시험 | 기동 명령 `grid.edit.set:<행>;<열>;<글>` · `grid.edit.cmd:<id>` · `grid.select:<행>;<열>` · `grid.dump:<파일>` — ★ **자동 E2E `scripts/mac-grid-edit-e2e.sh`**(§226 · SQLite 4 + Oracle 임시 표 2 · 18 검사 · 사전 검사 차단 포함) | `main.rs` · `scripts/` |

### 10-1. 실기 결함 수정(§221)

값 미반영(커밋 셀 선독 · `commit_live` 선행) · 클립보드/전체 선택 편집 한정 · 변경 목록 창(`grid.edit.changes`) · 행 식별 띠(초록/강조/빨강) · 실제 키 경로 시험 4 · 메타에 없는 객체 컬럼 재요청. **변경 판정 규칙** = 셀마다 (열, 새 값)을 원본과 따로 들고, 최종 값이 원본과 같으면 항목을 지운다(A→B→A = 미변경 · Esc = 기록 없음) — `ChangeSet::set_cell(original)`.

## 11. 남은 것(T-182 후속)

- ✅ 물리 키 숨은 열 재조회 = §13-7(T-231 · 09-26) · ✅ `grid.edit_refresh=local`/`rows` = §12-4-a(T-230 P1) · ✅ Shift+Tab(편집기 안 = 커밋 뒤 왼쪽 · 밖 = 이전 셀 · `Grid::set_shift` · §229) · ✅ 위키 [Data-Editing](wiki/Data-Editing.md).
- ✅ 값 보기 창 = 이미지 미리보기 · 파일로 저장/넣기 · CLOB 편집 → 커밋(§5 2차) · `grid.lob_view_max_mb` — 11-29 닫음(코드 대조 = `sqlprev_win.rs` Image 보기 · `FilePurpose::CellValue` · `grid_results.rs` `cell_load_file` · 설정 `grid.lob_image_preview` · 기동 명령 `cellview.save:` · `grid.edit.load:` · §5 E2E ⑩ · CLOB 커밋 = 10-09 실서버 ✓ · 아래 줄).
- ✅ **10-05(T-182 · 112차 win) 포커스별 키맵**: 결과 그리드에 포커스가 있을 때만 **F2 = 셀 편집 시작** · **Ctrl+D(맥 ⌘D) = 행 복제** — 전역 키맵의 F2(다음 북마크)·Ctrl+D(다음 같은 낱말 선택)는 그리드 밖에서 그대로 · 수식 키가 더 붙으면(Ctrl+F2 · Shift+F2 …) 전역 키맵 · 팔레트가 열려 있으면 적용 안 함 · 자동 반복 무시. `keymap.rs` `grid_focus_command`(+ 시험) · `app/event_loop.rs`(키맵 조회 앞 분기 → `grid.edit_command` → `after_grid_event`). 키 입력이 있어야 보이는 동작이라 자체 시험 없음 = 사용자 실기(U-180).
- ✅ 실서버 4방언 시험(SQL Server `@p` · PG `$n`·ctid/xmin · NULL 키 — Oracle·SQLite는 E2E ✓) · 편집 모드 페인트 예산(26 §5) · 확인표 U-* · `Caps.returning` — 11-29 닫음(실서버 4방언 = 10-06 ✓ MILESTONES · 페인트 예산 = 닫음(측정 = 예산 안) · 확인표 U-180 = TODO ✅ · `Caps.returning` = 하지 않음(사용자 결정 11-29)).
- ✅ **10-05 기준 남음 요약** = CLOB 편집 커밋 · 실서버 4방언 · 페인트 예산 · `Caps.returning` — 11-29 전부 닫힘(T-182 ✅ · 남는 선택 개선 = §5 프로그레시브 JPEG · 값 창 큰 파일 모드 · 이미지 확대/저장 형식 = 번호 없음 · 필요해지면 · PG 다시 읽기 표시 = T-532).
- ✅ **11-29 PG 다시 읽은 행의 표시(T-532)** = 처음 조회가 바인드 없는 단순 질의(서버가 모든 칸을 글로 보냄 · 열 타입 이름 빔)였으면 다시 읽기 열을 `CASE WHEN <열> IS NULL THEN NULL ELSE format('%s', <열>) END`로 받는다(서버 타입 출력 함수 = 단순 질의 글과 같음 · `::text`는 bool · char(n) · inet에서 달라 안 씀 · `gridedit_sql.rs` `pg_text_result` · `pg_text_expr`) → bytea `\x…` · timestamptz 세션 시간대 · interval · inet · 배열 · timetz가 처음 조회와 같은 글 · 바인드 조회(바이너리 길) · 다른 방언 = 종전 그대로 · 실서버 판정 56/0([journal 11-29 §20](journal/2026-11-29.md)) · 바인드 길 표시 = T-536.
- ✅ **11-29 시간대 붙은 날짜 칸 편집(T-533)** = Oracle TSTZ · TSLTZ · PG timestamptz · MSSQL datetimeoffset 칸에 오프셋 붙은 글(` ±HH:MM` · `±HH[:MM]` · `±HHMM` · `Z`)을 받아 정규형 `… ±HH:MM`으로 · 시간대 열만(보통 시각 열은 거절) · 값은 글로 묶고 문장에서 변환식(Oracle `TO_TIMESTAMP_TZ(…, 'YYYY-MM-DD HH24:MI:SS.FF TZH:TZM')` · PG `::timestamptz` · MSSQL `CAST(… AS DATETIMEOFFSET)`)으로 감싼다(NLS · 드라이버 날짜 바인드 무관) · 함께 T-535 MSSQL datetimeoffset 표시 정정(순간 · 원 오프셋) · 한계 = 지역명 시간대 입력 불가 · PG 다시 읽은 행 UTC 표시(T-532)([journal 11-29 §17](journal/2026-11-29.md)).
- ✅ **11-29 낮 값 창 긴 한 줄(⑤)** = nexa-ui `TextBox`에 4096바이트 넘는 줄의 접두 폭 캐시 + 그 줄 강조 생략(접힌 줄 모드는 유지) → 한 줄 글 다시 그리기 15~18배(32 MB = 7.3~7.5초 → 0.39~0.48초) · 열기 ≈2.5배(32 MB = 18.2 → 7.1초) · 보기 전환 ≈1.5배 · 여러 줄 글 불변 · 비용 = 열린 뒤 RSS 글자당 ≈4바이트(추정) · 남은 O(n) = 줄 글 · 배열 복사([journal 11-29 §14](journal/2026-11-29.md)) · 남음 = 보기 전환 · 열기의 선형 몫(필요해지면).
- ✅ **11-29 낮 수 칸 지수 입력**(T-531 판정 중 발견 · D-574 ④) = `9.99E125` 같은 지수 표기를 f64로 묶던 것 → `gridedit_sql::expand_exponent`가 자릿수 그대로 십진 글로 풀어 Decimal로 묶는다(|지수| ≤ 400 · 못 풀면 종전 길 · 시험 `exponent_input_expands_exactly`) · 실서버 Oracle 11값 · PG numeric/float8 · MSSQL decimal/float 4값 = 서버 변환과 같음([journal 11-29 §13](journal/2026-11-29.md)) · ⚠ 같은 판정의 TSTZ · TSLTZ 칸 = 오프셋이 붙은 글(그리드가 보여 주는 꼴)을 셀 검사가 거절(`CellSpec::validate` → `datetime::parse` · 상태줄 안내만 · 종전부터) = 개발 판단 대기.
- ✅ **11-29 다시 읽기 묶기(⑥)** = §12-4-a 표 줄 · 설정 `grid.edit_refetch_batch` · 판정 통과([journal 11-29 §11](journal/2026-11-29.md)) · `Caps.returning`(`RETURNING`/`OUTPUT`) = 하지 않음 · 페인트 예산 = 닫음(측정 = 예산 안 · 사용자 결정 11-29) · 결함 후보 = PG bytea 열이 다시 읽은 뒤 글 `\x…` → 바이트 표시로 바뀜(묶음 1 = 종전 길에서도 같음 · 값 자체는 같음으로 보임) · 남음 = 값 창 긴 한 줄(⑤ · 개발).
- ✅ **10-09 CLOB 편집 커밋 = 실서버 검증**(E2E `mac-grid-edit-e2e.sh` ⑬ · 임시 표 NSQLT_GE3 · 40,000자 파일 → `grid.edit.load` → 적용 → 서버 길이 40000 · Oracle(VARCHAR2 바인드 32,767 바이트 밖 = `OracleType::CLOB`) · PG text · SQL Server nvarchar(max) 3/3 ✓ · 표시 상한 `grid.lob_view_max_mb`는 값 창 표시 상한이지 커밋 상한이 아님) · **남음** = 값 창 큰 파일 모드(59) · 페인트 예산 · `Caps.returning`.

---

## 12. 다른 그리드 편집기 비교 · 최신 구조 제안(T-230 · 사용자 09-26 "변경 추적 · 수정 반영 · 필요할 때만 다시 읽기 · 행 단위 업데이트")

> 조사 09-26(공식 문서 우선 · ⚠ = 2차 출처). 도구 = DBeaver · DataGrip · SSMS · Azure Data Studio · TablePlus · Toad · SQL Developer · pgAdmin · HeidiSQL · Navicat · Beekeeper Studio · DbGate · Sequel Ace · Excel/Sheets · AG Grid/Handsontable/Glide.

### 12-1. 비교표

| 도구 | 변경 추적 | 전송 시점 | 트랜잭션 | 키 없음 | 저장 뒤 | 동시성 | UX 특징 | 알려진 결함 |
|---|---|---|---|---|---|---|---|---|
| DBeaver | 행 상태 3(Normal/Added/Removed) + 열별 diff(원본 보존 · 같아지면 변경 아님 ⚠) | Save/Cancel + Generate Script | 연결의 Auto/Smart commit | 오류 다이얼로그 → **전 열 키 / 가상 키**(프로필 저장) · ROWID류 가상 열 | 설정 `Refresh after update` = **편집된 행만 재조회**(PG RETURNING ⚠) | WHERE = 키만 · 배치 부분 성공 가능 | 삭제 빨강 · Set NULL/default · Advanced Paste(다중 행·NULL) · 상태 `PRIMARY KEY x`/`VIRTUAL` | 주석·다중 결과셋에서 "unique key 없음"(#37459) |
| DataGrip | 로컬 복사본 · 행 색 3종 · **선택 범위 Revert** | Submit(Ctrl+Enter) + Preview Pending Changes | Tx Auto/Manual(수동 = Submit 뒤 Commit/Rollback) | 읽기 전용 → "Select columns for row identification"(가상 키) | Reload Page 별도 | **update count ≠ 1 = 실패** · 병합 다이얼로그 | Set NULL/DEFAULT 단축키 · Clone Ctrl+D · CSV 줄 붙여넣기 | 메타 오래됨 → count 오류 |
| SSMS(Edit Top 200) | 행 스냅숏 | **행을 떠날 때 즉시 커밋** | 행별 자동 · 실패 행 마커 | 편집 가능하되 **전 열 WHERE**(text에 `%_[` = 잘못된 문장 KB 925719) | 그 행 재조회 · Ctrl+R 전체 | **옛 값 WHERE** → "Data has changed" 3택(덮어쓰기/서버값/취소) | NULL 타이핑 · Ctrl+0 · 조인/집계/식 열 읽기 전용 | 이진 열 편집 불가 |
| Azure Data Studio | SSMS식 | 행 이동 커밋 | 행별 | PK | 행 재조회(identity/getdate 미반영 결함 #6638) | — | 행 Revert 메뉴 | Esc 회귀 #9083 |
| TablePlus | 미커밋 강조(노랑/주황 ⚠) | ⌘S Commit + ⌘⇧P 코드 리뷰 · ⌘⇧⌫ Discard | 단일 커밋 · Safe Mode 5단계 | PG `ctid` · SQLite rowid 미지원(#3504) | 미명시 | — | ⌘I 삽입 · **⌘D 복제** | commit 혼동(#818) |
| Toad for Oracle ⚠ | 행별 Post | Post → Commit 2단계 | 수동/자동 | **ROWID 필수**(`EDIT emp`) | 재조회 | — | Show ROWID 옵션 | — |
| SQL Developer | 대기 변경 | Commit/Rollback 버튼 | Oracle 트랜잭션 | ROWID | Refresh | — | Single Record View · `…` 편집기 | — |
| pgAdmin 4 | 스테이징 | Save Data Changes(F6) 일괄 | **실패 = SAVEPOINT 롤백** · Auto commit/rollback 옵션 | **PK/OID 전부 선택**해야 편집 · 뷰 불가 | 재조회 | — | 빈칸 = NULL · `''` 입력 · Paste 행 = 새 행(SERIAL 보존 변형) · JSON 편집기 | — |
| HeidiSQL | 행 | **행을 떠나면 즉시 UPDATE**(끌 수 없음) | 자동 | 키 없으면 차단 · 선택 열에 키 없어도 차단(#2600) | — | — | Insert value ▸ NULL/함수 | 확인 없음 |
| Navicat ⚠ | 행 | 이동 시 저장 · 18 = Batch Apply/Discard | — | — | — | — | NULL vs 빈 문자열 구분 | — |
| Beekeeper Studio | **초록/빨강/주황** 3색 | Apply/Reset + Copy To Sql | 단일 트랜잭션 | PK 필수(SQLite rowid) | — | — | Backspace = NULL · 다중 행 붙여넣기 | **정렬/필터하면 스테이징 폐기** |
| DbGate 7.2 | 편집 가능 쿼리 결과(Premium) | SQL 미리보기 | — | PK 식별 | — | — | — | 세부 미문서 |
| Sequel Ace | 없음 | **셀 확정마다 즉시 UPDATE** | 자동 | PK | — | — | — | 식 기본값 INSERT 불가 · ENUM 무음 폐기 |
| Excel/Sheets | — | — | — | — | — | — | Enter 모드 vs Edit(F2) · Enter/Tab/Shift 이동 · **Ctrl+Enter 제자리** · 붙여넣기 = 앵커 확장 · 단일 값 → 범위 채움 | — |
| AG Grid | `undoRedoCellEditing` 10단계(정렬/필터/외부 갱신 시 초기화) · **Batch Editing**(pending = 렌더/복사에만 · 정렬·집계 미반영 · commit = undo 1단계) | — | — | — | — | — | `cellValueChanged`(commit 시) | — |
| Handsontable / Glide | UndoRedo 플러그인(`loadData` = 비움) / 상태는 호스트(`onCellsEdited` 일괄 · `onPaste` 탭/줄바꿈) | — | — | — | — | — | `afterChange(source)` | — |

### 12-2. 우리 현재 위치

이미 있음 = ChangeSet 오버레이 + 원복 감지(A→B→A 미변경) · 한 트랜잭션 + 문장당 affected=1 엄격 · PK→UK→전 열 · 적용 뒤 전체 재조회 · NULL 메뉴/Delete · 복제/삽입/삭제 · TSV 붙여넣기 행 확장 · 읽기 전용 사유 · SQL 미리보기 · 변경 목록 창 · 행 식별 띠(초록/강조/빨강). 도구 중 **DataGrip + Beekeeper + DBeaver의 합집합**에 가깝고, 없는 것은 행 단위 재조회 · 동시성 옵션 · 가상 키 · 충돌 UX · 정렬 중 보존 검증.

### 12-3. 제안 구조(2025~26 · 채택)

1. **변경 집합** = 지금 모델 유지(행 상태 {Clean, Modified{열 → (원본, 새 값)}, Inserted, Deleted} · 같아지면 제거) + **행 식별자 고정**(원본 행 index/키) → 정렬·필터는 뷰 투영이라 ChangeSet이 살아남는다(Beekeeper의 "정렬 = 폐기" 회피 · 지금은 편집 중 정렬 잠금 → **정렬 허용 + 보존**으로 바꾼다 · pending 값은 정렬·Σ에 미반영을 명시 = AG Grid).
2. **적용 파이프라인**(지금과 같음 · 보강) = 검증 → `SqlGen`(변경 열만 SET · 키 WHERE) → 미리보기 → `gate_open` → 한 트랜잭션(수동 커밋 = 열린 트랜잭션에 참여 · **SAVEPOINT**로 부분 실패 격리 = pgAdmin) → affected≠1 = 롤백 + 실패 행 마커 → 커밋 → **재조회 전략 §12-4**.
3. **행 단위 재조회(P1)** — 아래.
4. **낙관적 동시성 옵션** `grid.edit_concurrency = key | key_old | all_old`: `key`(기본 · DBeaver/DataGrip) · `key_old` = 변경한 열의 **옛 값만** WHERE에 추가(충돌 감지 ↔ LOB 회피의 균형 · 권장 기본 후보) · `all_old` = SSMS식(LOB/float/text 제외 규칙 필수). affected=0 = "다른 사용자가 수정/삭제" 충돌.
5. **충돌 UX** = 행 단위 3택(SSMS): 덮어쓰기 / 서버값 다시 읽기(내 변경은 diff로 유지) / 계속 편집 — 전체 취소가 아니라 그 행만. **✗ 12-04 제외(T-230 · 충돌 3택 · `Caps.returning` · 편집 중 정렬 보존 · 데이터 보호는 61 §1-7 세 겹 · 요청이 오면 새 번호)**
6. **되돌리기 층** = L1 셀 편집기(Esc = 원값) · L2 ChangeSet 연산 로그(셀·붙여넣기 묶음·행 삽입/삭제 = 1단계 · 지금 있음) · L3 적용 뒤 = "역 ChangeSet 만들기" 제안만(자동 실행 금지) · **선택 범위 Revert**(DataGrip).
7. **키보드 표준** = Enter/F2/더블클릭 편집 · Enter 확정+↓ · Tab 확정+→ · **Ctrl+Enter 제자리 확정** · Esc 취소 · Ctrl+0/Delete = NULL · Ctrl+D 복제(그리드 포커스 한정) · Ctrl+S 적용 · Ctrl+Shift+P 미리보기.
8. **키 없음 3안** `grid.edit_no_key = readonly | all_columns | rowid`(Oracle ROWID · PG ctid(VACUUM 뒤 무효 → 재조회 시 재확인) · SQLite rowid · MSSQL %%physloc%%) + **전 열 키 경고 배지 + 사전 `SELECT COUNT(*)` 검사 옵션**(DBeaver 경고 · SSMS 다중 행 방지).
9. **Set DEFAULT**(기본값 괄호 표시) · NULL vs `''` 구분 표시 · 단일 값 → 선택 범위 채움 · SERIAL/IDENTITY 열 건너뛰기 옵션(pgAdmin).

### 12-4. 행 단위 재조회(사용자 "필요한 경우만 다시 읽기 · 행 단위 업데이트")

| 단계 | 규칙 |
|---|---|
| 기본 | 적용 성공 뒤 **변경·추가된 행만** `SELECT <원 select 목록> FROM t WHERE 키 IN (…)`(키가 하나면 `IN` · 복합이면 `OR (k1=… AND k2=…)` 묶음 · 100행 단위)로 다시 읽어 그 행만 교체 · 삭제 행은 로컬 제거 · 다른 행·스크롤·선택·정렬은 그대로 |
| 왕복 0 후보 | PG/SQLite `RETURNING *` · MSSQL `OUTPUT INSERTED.*` · Oracle `RETURNING … INTO`(열 지정) — `Caps` 포트에 `returning: None/Clause/Output` 추가 시 UPDATE/INSERT 응답에서 바로 |
| 추가 행의 키 | INSERT 뒤 키를 모르면(시퀀스/IDENTITY) `RETURNING`으로 받거나 → 없으면 그 행만 **전체 재조회 폴백** |
| 전체 재조회 폴백(순수 판정 + MC/DC) | 키 없음(전 열 키) · 원 문장이 ORDER BY로 순서가 바뀔 수 있고 사용자가 "정렬 반영"을 켬 · 트리거/생성 열이 있다고 메타가 말함(다른 행도 바뀔 수 있음) · Σ 건수/페이지 상한(`more`) 상태 · 서버 페이지 이어 받기 중(커서) · 설정 `grid.edit_refresh = full` |
| 로컬 반영(`local`) | 재조회 없이 ChangeSet 값을 세트에 굳힘(서버 기본값·트리거 결과는 모른다는 배지) — 오프라인/느린 망용 |
| 구현 | `ResultData`는 `Arc` 세그먼트(불변) → 행 교체 = **덧그림 층 2(committed overlay)** 또는 세그먼트 `Arc::make_mut`(변환 스레드 공유 시 복사) — 덧그림 층이 DR-33에 맞다(세트 불변 · 뷰는 그대로) |
| 설정 | `grid.edit_refresh = rows(기본) | full | local` |

#### 12-4-a. 구현(T-230 P1 · 09-26 · journal §228 · **D-219 기본값 `rows`** 한 줄 고지)

| 조각 | 자리 | 내용 |
|---|---|---|
| 재조회 문장 | `gridedit_sql::refetch_stmt(inp, cs, original, row) -> Option<ExecRequest>` | `SELECT <결과 열 그대로 · 숨은 열 = where_expr> FROM t WHERE 키`(행마다 하나 · ★ 11-29 묶음 = 아래 '다시 읽기 묶기' 줄) · 기존 행 = 키 원본 값(그 행에서 **키를 고쳤으면 새 값**) · 추가 행 = 입력한 키 · **None(→ 전체 재조회)** = 추가 행 키 비었음(시퀀스/IDENTITY) · 물리 식별자 행 추가(rowid 모름) · 키 값이 식(`now`) · 키 없음 |
| 실행 | `Cmd::Apply { stmts, refetch }` → 워커가 `apply_changes` **성공 뒤 같은 세션**에서 `Runner::query_req_once`(바인드 단문 · 상한 2행) → `ConnOutcome::Applied { rep, refetched }` | 수동 커밋이면 열린 트랜잭션 안에서 읽는다(자기 변경이 보임) · 적용 실패면 재조회 0 |
| 제자리 갱신 | `Grid::apply_done_rows(refetched) -> bool` | 결과가 **행마다 정확히 1행**이고 열 수가 같을 때만: 수정 행 = `ResultData::set_row`(`Arc::make_mut` — 변환 스레드가 쥔 세그먼트만 복사) · 추가 행 = `push_row`(가상 index n+k → 새 번호 · **표시 자리 유지**) · 삭제 행 = `remove_rows`(한 번 다시 짬) · `row_order` 재매김 · Σ = +추가 −삭제 · 정렬 유지(`apply_sort`) · 텍스트 보기 캐시 비움 · 덤프 `patched=u/i/d`. false(다른 세션 삭제 · PG ctid 변경 · 키 모호 · 오류) → 호스트가 **전체 재조회** |
| 호스트 | `ConnOutcome::Applied` | `grid.edit_refresh`: `rows`(기본 · D-219) = 제자리 갱신 시도(삭제만이면 재조회 0으로 제거) → 실패 시 전체 재조회 · `requery` = 늘 전체 · `local` = `apply_done_local` — 편집한 값을 **종류대로 변환해 세트에 굳힘**(`bound_of` · 서버 기본값·트리거 결과는 모른다) · 로그 "바뀐 행만 제자리에서 다시 읽었습니다" · 공통 몸통 `patch_rows` |
| ★ 다시 읽기 묶기(11-29 · T-182 ⑥ · 사용자 결정 11-29 ⑥ · [journal 11-29 §11](journal/2026-11-29.md)) | `gridedit_sql::refetch_batch` · `refetch_chunk` · `split_tagged` · 워커 · 설정 `grid.edit_refetch_batch`(Int 1~200 · 기본 50 · 1 = 종전 행마다 한 문장) | 행마다 왕복하던 다시 읽기를 `SELECT 0, <열> FROM t WHERE <키0> UNION ALL SELECT 1, … ` 한 문장으로 묶는다(앞 열 = 순번 · 바인드 번호는 이어짐 · 조각 크기 = 설정 ∧ 900/키 열 수) → 돌아온 행을 순번으로 갈라 행마다 결과를 만든다 · **조각 하나라도 오류(예: LOB/LONG의 UNION ALL 제약) · 순번 불명 · 행 수 어긋남이면 종전 행 단위로** 다시 읽는다 · 사전 검사 · 1행 보호 · 문장 수는 그대로(§14) · 판정 = 실서버 3방언 + SQLite에서 100칸 적용의 다시 읽기 비용 Oracle ≈ 10.1초 → 0.4초 · PG 11.8 → 0.5 · MSSQL 5.3 → 0.1(왕복 ≈ 120~180 ms 환경 · 적용 시작~"Applied") |
| 시험 | nsql-core `result_data_set_push_remove_rows`(세그먼트 경계 · 공유 세그먼트 복사) · gridedit_sql `refetch_stmt_cases` · grid `apply_done_rows_patches_in_place`(수정 1·추가 1·삭제 1 → `patched=1/1/1` · 자리 유지 · Σ 보정 · 1행 아니면 false) · E2E `patched=3/1/0`(①) `1/0/1`(②) `1/0/0`(⑦ rowid · Oracle ⑥) | PG ctid = UPDATE 뒤 바뀌어 재조회 0행 → 전체 재조회 폴백(정확 · D-217) — `RETURNING`(`Caps.returning`)은 후속 |

### 12-5. 우선순위(TODO 등재)

1. **P1 행 단위 재조회**(§12-4 · `refresh=rows` 기본 · 폴백 판정 순수 함수 + MC/DC · `Caps.returning`) 2. **P1 정렬/필터 중 ChangeSet 보존**(잠금 해제 · pending 미반영 명시) 3. **P2 동시성 `key_old` + 충돌 3택** 4. **P2 전 열 키 경고 배지 + 사전 COUNT 검사** 5. **P2 Set DEFAULT · NULL/`''` 구분 · 범위 채움 · SERIAL 건너뛰기** 6. **P3 실패 행 마커 + 그 행만 재시도 · SAVEPOINT** 7. **P3 키보드 표준(Ctrl+Enter · Ctrl+0 · Ctrl+D 그리드 한정)** 8. **P3 ROWID/ctid/rowid 키 3안**.

출처: DBeaver Data-Editor/Virtual-Keys/Data-Editor-preferences · DataGrip submitting-and-reverting-changes/data-editor-and-viewer/rows · MS Learn work-with-data-in-the-results-pane · troubleshoot error-use-ssms-update-row-table · ADS #6638 #9083 · TablePlus docs/이슈 #266 #3504 · pgAdmin editgrid/query_tool · HeidiSQL help/#2600 · Beekeeper editing-data/#1532 · DbGate 7.2.0 · Sequel Ace #1935 #2616 · AG Grid undo-redo-edits/cell-editing-batch · Handsontable undo-redo · Glide editing.

---

## 13. 수정 행 식별 기준 · 허용 범위 검토(사용자 09-26 · D-214~D-218)

### 13-1. 식별 등급(허용 범위)

| 등급 | 조건 | 판정 | WHERE | 비고 |
|---|---|---|---|---|
| **1급 · 바로 편집** | PK 또는 UNIQUE(NOT NULL) 제약이 있고 **그 열이 결과에 전부** 있다(✅ 11-07 구현 = UNIQUE는 **열 전부 NOT NULL일 때만** 1급 · NULL 허용·모름 = 제외 → 주입/2급/3급 · `editable::classify` · [journal 11-07 §2](journal/2026-11-07.md)) | 편집 가능 · 경고 없음 | 키 열 = 원본 값 | 사용자 의견과 같다. UNIQUE에 NULL 허용 열이 섞이면 `IS NULL` 비교 = 여러 행일 수 있어 **NOT NULL 유니크만** 1급(NULL 허용 유니크는 3급 규칙 적용) |
| **1급-보완** | PK/UK는 있는데 결과에 키 열이 빠졌다(`SELECT a, b FROM t`) | 두 길 — ⓐ **숨은 키 열 자동 주입**(단일 테이블 문장이라 `SELECT <키 열들>, a, b FROM t …`로 재조회 · 화면에는 숨김) ⓑ 읽기 전용 + 이유 "키 열이 결과에 없음" | 키 열 | DBeaver = 읽기 전용/가상 키 · 우리는 ⓐ를 기본 후보(`grid.edit_hidden_keys` · D-214) |
| **2급 · 물리 행 식별자** | 키가 없지만 DBMS가 행 주소를 준다 | 편집 가능 · 배지 "ROWID" | `<alias>.ROWID = :p`(등) | §13-3 표 · 문장에 `<alias>.ROWID AS "__nsql_rid"`를 주입해 재조회(단일 테이블·별칭 판정이 이미 있다) |
| **3급 · 전 열 비교** | 키도 행 식별자도 없다(MySQL 힙 · SQL Server 힙 등) | 편집 가능하되 **경고 배지 + 사전 건수 검사**(`SELECT COUNT(*) … WHERE 전 열`이 1인 행만) + 영향 1행 엄격(지금 `grid.edit_strict`) | 비교 가능한 모든 열 = 원본 값(NULL = `IS NULL`) | §13-4 제약 · 검사 왕복 1회 추가(행 수만큼 IN 묶음) |
| **읽기 전용** | 조인·집계·DISTINCT·집합·식/별칭 열 · 뷰(갱신 가능 뷰는 후속) · PROD · 설정 끔 · 3급인데 비교 불가 열만 남음 | 상태줄 이유 | — | 지금과 같음 |

### 13-2. 키 값을 수정할 때(유일성 위반)

- WHERE는 **원본 키 값**으로 가므로 UPDATE 자체는 가능하다(지금 구현). 위반은 **서버 제약**에서 난다(ORA-00001 · PG 23505 · SQL Server 2627/2601 · SQLite 19 · MySQL 1062) → 우리는 한 트랜잭션이라 **전부 롤백 + 실패 문장의 행 표시**(자동 커밋 모드) · 수동 모드는 부분 적용 상태를 사용자가 커밋/롤백.
- 클라이언트가 **막을 수는 없다**(다른 세션·화면 밖 행을 모른다). 할 수 있는 것 = ① **사전 검사(권장 · D-215)**: 변경 집합 안에서 같은 키가 둘 이상이 되면 적용 전 거부("키 중복 A=1이 2행") · 화면에 있는 행과의 충돌도 함께 · 서버 검사 옵션 = `SELECT 키 FROM t WHERE 키 IN (새 값들)`로 이미 있는 값 미리 확인(왕복 1) — ✅ 11-07 `grid.edit_key_check`(기본 on · 집합 COUNT 사전 검사 · 0이 아니면 쓰기 0 · D-468 · [journal 11-07 §3](journal/2026-11-07.md)). ② **순서**: 키를 비우거나 바꾸는 행을 먼저(DELETE → 키 변경 UPDATE → 나머지 UPDATE → INSERT)로 "옮겨 간 자리에 새 값이 들어오는" 흔한 경우를 통과시킨다. ③ **맞교환(A↔B)**: 임시 값 경유(2단계 UPDATE)는 도메인 밖 값이 필요해 일반해가 없다 → **지연 제약**이 있는 DBMS(Oracle `DEFERRABLE INITIALLY DEFERRED` · PG `SET CONSTRAINTS ALL DEFERRED` — 제약이 DEFERRABLE로 만들어졌을 때만 · SQL Server/MySQL/SQLite 없음)에서만 자동 처리 가능 · 그 밖은 "키 맞교환은 두 번에 나눠 적용" 안내. → ✅ 11-07 **맞교환 = 거절 + 두 번에 나눠 적용 안내로 종결(지연 제약 자동 처리는 하지 않음 · D-468)**.
- 정리: **키 열 편집은 허용**(DBeaver·DataGrip 동일) · 사전 중복 검사 + 순서 규칙 + 서버 오류의 행 표시가 대안이다.

### 13-3. DBMS별 행 식별자(확보 가능성)

| DBMS | 식별자 | 얻는 법(단일 테이블 문장 주입) | 안정성 | 판정 |
|---|---|---|---|---|
| Oracle · Tibero | `ROWID`(IOT = `UROWID`) | `SELECT a.ROWID AS "__nsql_rid", … FROM t a` | 행 이동(`ENABLE ROW MOVEMENT` 파티션 이동 · `SHRINK`) · 테이블 재생성 전까지 안정 · 세션 간 동일 | **2급 채택**(Toad·SQL Developer 방식) |
| PostgreSQL | `ctid` (+ `xmin`) | `SELECT a.ctid, a.xmin, …` | **UPDATE마다 바뀐다**(MVCC 새 튜플) · VACUUM FULL/CLUSTER로도 변경 → 같은 스냅숏 안에서만 유효 · 적용 뒤 **반드시 재조회**(§12-4 rows) · `xmin` 비교 = 낙관적 동시성 검사 무료 | **2급 채택(조건부)** — 한 번 적용하면 그 행의 ctid는 폐기하고 재조회 값으로 교체 · 실패(0행) = "다른 세션이 바꿈" |
| SQLite | `rowid` | `SELECT a.rowid AS "__nsql_rid", …` | `INTEGER PRIMARY KEY` 없는 표는 `VACUUM`에 바뀔 수 있음 · `WITHOUT ROWID` 표는 없음(그 표는 PK 필수라 1급) | **2급 채택** |
| SQL Server | `%%physloc%%`(비문서 · file:page:slot) | `SELECT a.%%physloc%%, …` | 페이지 분할·갱신·재구성에 변함 · 힙 전달 레코드 · 문서화 안 됨 | **비권장** → 힙은 3급 또는 읽기 전용(SSMS도 전 열 WHERE) · 클러스터 키/유니크 인덱스가 있으면 1급 |
| MySQL · MariaDB | InnoDB 숨은 `DB_ROW_ID`(접근 불가) · `_rowid`는 정수 유니크 NOT NULL 열의 별칭일 뿐 | — | — | **없음** → 3급 |
| DB2 | `RID()` · `RID_BIT()` | 함수 열 주입 | REORG 전까지 | 확장 드라이버 후속 |
| ODBC 폴백 | 뒤의 DBMS를 모름 | — | — | 1급/3급만 |

### 13-4. 전 열 비교가 "해결"이 되는가(기술 검토)

- 성립 조건 = 결과의 모든 열이 **비교 가능**하고 그 조합이 **행마다 유일**할 때만. 깨지는 경우: ① 완전 중복 행(로그·집계 원천 테이블) → 영향 2행 → 엄격 검사가 막는다(수정 불가로 안내) ② 결과가 열 부분집합(`SELECT a, b`)이라 유일하지 않음 ③ **비교 불가 열**: Oracle CLOB/BLOB/LONG(ORA-00932) · SQL Server text/ntext/image·`xml`·`geometry`(= 비교 불가 · SSMS KB 925719의 `%_[` 문제) · PG json(`jsonb`만 비교 가능)·xml · 실수(`FLOAT`/`BINARY_DOUBLE` 표시 반올림 ≠ 저장값) · 시각(표시 정밀도 · 시간대) · `CHAR` 뒤 공백(패딩 의미) · 대소문자 무시 정렬(SQL Server 기본 CI 조합 = 더 많은 행 일치) · 트레일링 공백 무시(MySQL PAD SPACE).
- 규칙(D-216): 비교 열에서 LOB/실수/긴 문자(>4000)/xml/json/공간형은 **제외**하고, 제외 뒤 남은 열로 **사전 건수 검사**(행마다 `COUNT(*)=1`)를 통과한 행만 적용 · 하나라도 2+면 그 행은 "식별 불가"로 적용 제외(다른 행은 진행) · 값은 **원본 `Value`를 그대로 바인드**(문자열로 되돌리지 않는다 · 정밀도 손실 회피).
- 결론: 전 열 비교는 **마지막 폴백**이지 해결책이 아니다 — 사용자 요구대로 "가능한 모든 컬럼"을 쓰되 위 제외·검사와 함께라야 안전하다.

### 13-5. 낙관적 동시성(같은 자리에서)

`grid.edit_concurrency = key(기본) | key_old(변경 열의 옛 값 추가 · 권장 후보) | all_old` — PG는 `xmin`, Oracle은 `ORA_ROWSCN`(행 수준 `ROWDEPENDENCIES` 표만 정확), SQL Server는 `rowversion` 열이 있을 때 자동 채택. 영향 0행 = "다른 세션이 수정/삭제" 충돌 3택(§12-3 5).

### 13-6. 결정 대기

- **D-214** 키 열이 결과에 없을 때 = 숨은 키 열 자동 주입(재조회 1회) vs 읽기 전용 — 권장 = 주입(설정 `grid.edit_hidden_keys` on) → D-225 기본 off(§15 · REGISTRY 기본 `off` · 11-01 정합).
- **D-215** 키 값 수정 = 허용 + 변경 집합 안 중복 사전 검사(+ 서버 사전 검사 옵션) + 순서 규칙(키 변경 UPDATE 먼저).
- **D-216** 전 열 비교의 제외 열 규칙과 사전 건수 검사 기본 on.
- **D-217** PG ctid 채택 시 적용 뒤 행 재조회 필수(§12-4 rows와 묶음) · xmin 동시성 기본 on.
- **D-218** SQL Server 힙 = `%%physloc%%` 미사용(3급/읽기 전용).

구현 순서(T-231): 1급-보완(숨은 키 주입) → 2급(Oracle ROWID · SQLite rowid · PG ctid+xmin) → 3급 제외 규칙+사전 검사 → 키 중복 사전 검사·순서 → 동시성 옵션. 판정 = 순수 함수(`editable::classify`) + MC/DC 시험.

### 13-7. 구현(T-231 · 09-26 · journal §227)

| 조각 | 자리 | 내용 |
|---|---|---|
| 등급 판정 | `editable.rs`(순수 함수) | `classify(dialect, cols, keys, policy, injected) -> Tier { Constraint · NeedHiddenKeys · NeedPhysical · Physical · AllColumns · None }` — 순서 = PK 전부 → UK 전부 → (미주입·정책) 빠진 키 열 주입 → 주입된 물리 열 → (미주입·정책·방언) 물리 식별자 주입 → 비교 가능한 전 열 → 없음. `comparable(dialect, col)` = D-216 제외 규칙(LOB·LONG·실수·xml/json(jsonb 제외)·공간형·SQL Server text/ntext/`MAX`·> 4000 문자·이진·숨은 열). MC/DC 시험 5(`tier1_*` · `tier1b_*` · `tier2_*` · `tier3_*`) |
| 문장 주입 | `gridedit_sql::inject` | 원문의 최상위 `FROM`(주석·문자열·인용·괄호 밖 · `find_top_from`) 앞에 `, 숨은 열…`을 덧붙인다 — **원본 열 index 유지**(숨은 열은 뒤). `SELECT *`는 Oracle이 `*` 뒤 열을 허용하지 않아 `<별칭|테이블>.*`. 별칭은 `analyze`가 포착(`EditTarget.alias` · `AS` 처리 · 인용 별칭 = None → 주입 없이 3급). 물리 식별자 = `physical_cols(d)`: Oracle `ROWID` · SQLite `rowid` · PG `ctid`+`xmin`(바인드 = 문자열 → `($n::text)::tid`/`::xid` · 드라이버 디코더 TID/XID 추가) · SQL Server/MySQL 없음(D-218) |
| 그리드 | `grid.rs` `InjectPlan{orig, sql, hidden}` | `set_keys` → `classify_apply` → 주입 필요 = `EditRequest::Requery{sql}` + 상태 "행 식별 열을 가져오는 중…" · 결과가 계획의 문장으로 돌아오면(`same_stmt`) 판정은 원문으로 · 뒤쪽 n열 = `ColMeta::mark_hidden`(읽기 전용 · `where_expr`/`bind_cast`) · **`col_order`에서 제외 = 화면·복사·텍스트 보기·⌘A·붙여넣기 전부 자동 제외** · 적용 뒤 재조회도 같은 문장이라 계획이 산다 · 다른 문장 = 계획 폐기. 실패(`requery_failed` — 오류·게이트 닫힘 · WITHOUT ROWID 표 등) = 원문 복귀 + `inject_tried`(같은 문장에 다시 시도 안 함) + 주입 없이 재판정(3급/읽기 전용 `NoKey`) · `replace_rows`(엄격 교체) 뒤 편집 상태 재준비 |
| 생성 | `gridedit_sql::generate` | WHERE = `where_expr`(물리 식별자 · 인용 없음) 또는 인용 열 이름 · 숨은 열은 SET/INSERT에 없다(read_only) · **키 열을 바꾸는 UPDATE 먼저**(D-215 ② `rows.sort_by_key(!key_edit)`) · 동시성(§13-5) `GenInput.concurrency` = `Key`/`KeyOld`(그 행에서 수정한 비교 가능 열의 옛 값)/`AllOld`(비교 가능한 모든 열 · DELETE에도) → 사전 검사문도 같은 WHERE(다른 세션이 바꿨으면 0행 = 쓰기 0) · `KeyKind::Physical` 미리보기 머리 주석 |
| 설정 | `grid.edit_hidden_keys`(on → D-225 기본 off · §15) · `grid.edit_rowid`(on → D-225 기본 off · 11-01 정합) · `grid.edit_all_cols`(on) · `grid.edit_concurrency`(key/key_old/all_old · 기본 key) | 끄면 그 등급을 건너뛴다(rowid 끔 = 3급 · all_cols 끔 = 읽기 전용) |
| 시험 | 단위 = editable 5 · gridedit_sql +4(`analyze_alias` · `inject_hidden_columns` · `generate_physical_where_and_cast` · `key_edit_first_and_concurrency`) · grid +3(`physical_inject_requery_then_hidden_column` · `requery_failed_falls_back_to_all_columns` · `hidden_key_inject_when_pk_missing`) · E2E `scripts/mac-grid-edit-e2e.sh` ⑦ SQLite rowid = 완전 중복 행도 정확히 1행 ⑧ PK 빠진 결과 = 숨은 키 주입 · Oracle ⑨ 숨은 ID ⑩ 중복 행 ROWID(임시 표) | PG는 서버가 없어 단위 시험만(ctid/xmin 캐스트 문장 · 디코더) — Codespaces에서 실증 남음 |

남음: ~~PG 실서버 실증~~ ✅ 10-10 E2E ⑤⑩ PG Physical(PASS 96/0 · [journal 10-10](journal/2026-10-10.md)) · 적용 뒤 **행 단위 재조회**(§12-4 rows · PG ctid는 UPDATE마다 바뀌므로 지금은 전체 재조회 `grid.edit_refresh=requery`가 값을 새로 받는다) · ~~서버 사전 검사 옵션~~ ✅ 11-07 `grid.edit_key_check` · ~~지연 제약 맞교환~~ ✅ 거절 + 안내로 종결(D-468) · ~~상태줄/헤더 배지 "ROWID"~~ ✅ 11-07 `grid.col_key_icons`(1급 = 키 열 머리 `KEY` 파랑 · 2급 = 모서리 칸 `RID` 파랑 · 3급 = 모서리 `ALL` 빨강 · [journal 11-07 §2](journal/2026-11-07.md)) · 행 단위 재조회 = §12-4-a ✅(T-230).

---

## 14. 데이터 보호 불변식(사용자 09-26 핵심 규칙 · 구현 완료)

| 겹 | 규칙 | 구현 |
|---|---|---|
| ① 사전 검사 | UPDATE/DELETE마다 같은 WHERE의 `SELECT COUNT(*)`를 **쓰기 전에** 전부 실행 · 하나라도 ≠ 1이면 **아무것도 쓰지 않는다** | `EditStmt.guard`(`gridedit_sql::generate`) → `Runner::apply_changes` 1단계 · 오류 = `ApplyPhase::PreCheck` + 라벨 `UPDATE #3 (ID=5)` + "target rows = n" |
| ② 영향 행 수 | 실행 문장마다 affected = 1(INSERT 포함) · 아니면 즉시 중단 · **설정으로 끌 수 없음**(`grid.edit_strict` 폐기) | `apply_changes` 2단계 · `ApplyPhase::Execute` |
| ③ 되돌림 | 자동 커밋 = 우리가 연 트랜잭션 전체 롤백 · 수동 커밋 = `SAVEPOINT nsql_edit`(방언별: Oracle/PG/SQLite/MySQL `SAVEPOINT` · SQL Server `SAVE TRANSACTION`) → 실패 시 `ROLLBACK TO` · 성공 시 `RELEASE`(PG/SQLite/MySQL) · 되돌리기 실패 = `rollback_needed` | `ApplyReport { rolled_back, rollback_needed, tx_left_open }` · 호스트 문구 `StGeAutoRolledBack` / `StGeSavepointBack` / `StGeRollbackNeeded`(토스트 + 상태줄 + 로그) |
| 유일성 | 적용 대기 변경 안에서 키 튜플 중복(수정된 키 · 추가 행 · 손댄 기존 행) = 적용 전 거부 `StGeDupKey`(NULL 키 제외) · 서버 제약 위반은 ②·③ | `generate` 앞부분 · 시험 `duplicate_key_among_pending_is_rejected` |
| 보고 | 원인 상세 = 단계 · 문장 번호 · 라벨(종류 #행 (키=값)) · 메시지/행 수 · 되돌림 상태 | `ConnOutcome::Applied` 처리 |
| 트랜잭션 로그·수동 모드(§234 · 09-26) | 실행한 문장마다 트랜잭션 로그 한 줄(`ApplyReport.log` · 사전 검사 = Util · 실행문 = User · 수동 모드에서 실제로 남은 문장만 열린 트랜잭션에 붙임 = pending 수) · **시작문 없는 방언(Oracle)도 쓴 문장이 있으면 `tx_left_open`**(커밋/롤백 버튼·대기 표식 · 종전엔 미커밋 변경이 표시 없이 남았다) | `apply_changes` 마무리 · 호스트 `txlog.begin/done/attach_tx` · 덤프 `txlog.dump:` · E2E ⑨ |

원칙: 프로그램의 판단 미스·버그로 데이터가 훼손되는 일은 없어야 한다 — 앞으로의 자동 DML(행 단위 재조회의 RETURNING 등 포함)도 같은 세 겹을 지난다(CLAUDE.md §3 · 61 §1-7).

## 15. 09-27 결정 D-225 · 설계 "수정용 실행(1회)"(사용자 요청 · **지금은 아님** — 요청 시점에 개발)

### 15-1. D-225(사용자 결정 09-27 · 성능 우선) — 재조회는 기본 안 함

- 배경: 키 없는 표를 `SELECT *`로 조회하면 2급 재조회가 **실행마다** 한 번 더 붙어(로그·카드 2장) 사용자 "성능을 너무 깎아먹는 설정".
- 결정: `grid.edit_hidden_keys` · `grid.edit_rowid` **기본 off**(`Policy::default()`도 같게). 편집은 유지 — 결과에 PK/UK가 있으면 1급, 아니면 **3급**(비교 가능한 전 열 · 사전 검사가 1행을 보증).
- 사용자가 판단해 켠다: 그리드 편집 툴바 **⚿ 행 식별 열 가져오기(재조회 1회)** = `grid.edit.identify`(3급이고 올릴 길이 있을 때만 활성 · `Grid::edit_identify` = 이 결과에 한해 `Policy::eager()`) · 3급 판정 때 상태줄 힌트(`StGeIdentityHint`) · 자체 시험 `grid.edit.cmd:grid.edit.identify` · 덤프 `identify=`.
- 시험 · E2E: 주입 경로를 시험하는 시나리오는 두 키를 **명시적으로 켠다**(`mac-grid-edit-e2e.sh` ⑧ · 실서버 ⑤⑨⑩).

### 15-2. 설계 — "수정용 실행"(Run for edit · 1회 실행으로 편집 환경까지)

**목표**: 사용자가 "향후 수정을 위한 쿼리 실행"을 고르면, 내부적으로 재조회가 필요하더라도 **표면상 1회**로 보이고, 가능하면 **처음부터 키/ROWID를 실어 1회로 끝낸다**.

| 단계 | 내용 | 이미 있는 기반 | 남은 일 |
|---|---|---|---|
| ① 사전 분석 | 실행 **전에** 문장이 단일 표 SELECT인지 · 대상 표(스키마·별칭) · 최종 열 목록을 얻는다 | `gridedit_sql::analyze` → `EditTarget{table, alias}` · `select_end`/`find_top_from`/`code_span`(주석·문자열 인식) | `SELECT *`/`A.*`의 열 전개(카탈로그 L2 컬럼) · DISTINCT/GROUP BY/UNION/집계 = 대상 아님 판정 |
| ② 키 결정 | 카탈로그 PK/UK(`sess.key_cache` · `nsql_catalog` 키 조회)와 최종 열을 대조 → 1급이면 그대로 · 빠진 키 열 있으면 그 열 · 키 없으면 물리 식별자 | `editable::classify`(결과 열 대신 **예상 열**로) · `physical_cols(dialect)` | 키 메타가 아직 없으면(L2 미적재) **먼저 한 번 조회**(작고 캐시됨) 또는 as-is 실행으로 폴백 |
| ③ 문장 재작성 | `inject()`로 숨은 열을 **첫 실행 문장에** 붙인다 = 실행 1회 | `gridedit_sql::inject`(09-27 주석 안전) | 감싸기(`SELECT q.*, … FROM (원문) q`)는 Oracle ROWID·ctid가 서브쿼리 밖으로 안 나오므로 **재작성(주입)이 정답** · ORDER BY·FETCH FIRST 뒤에 오는 주입 위치 검증 |
| ④ 표면 | 카드 1장 · 로그 1줄(원문 + "수정용 열 N 추가" 꼬리표) · 결과 탭 제목은 원문 기준 · 숨은 열은 화면·복사에서 제외(지금과 같음) | 실행 Facade(43 §11) · `set_result_origin` | Facade에 `RunKind::ForEdit` 추가 · 카드 라벨 · `Copy SQL`은 원문 |
| ⑤ 진입 | Run ▸ "수정용 실행"(툴바 버튼 · 키맵 `run.for_edit` · 팔레트) | 키맵 122 항목 구조 | 명령·아이콘·i18n · 프로필 유형 PROD 확인(`run.prod_confirm`)과 결합 |
| ⑥ 폴백 | ①②가 실패(대상 못 정함 · 메타 없음)하면 as-is 실행 + 온디맨드 `identify` 안내 | D-225 경로 | — |

**기반 자료(요청 시점에 바로 쓰도록)**: 이 절 + `analyze`/`inject`/`classify` 시험 · 4-DBMS 물리 식별자 표(§13-3) · 메타 3층([85](85-metadata-layers.md) L2 컬럼 워머) · 사전 검사 비용 실측(journal 09-26 §8).

## 16. 미적용 편집을 잃는 순간(11-21 · 사용자 · T-507 · d2cf2bf5)

> 원칙 = 그리드에 **적용하지 않은 편집**(셀 수정 · 행 추가 · 행 삭제 표시)이 있는 채로 그 결과를 없애는 동작은 **묻고 나서** 한다 — 편집기 탭 닫기 확인과 같은 부품(상태 팝업 · 위험 항목 빨강 · 바깥 클릭 = 취소).

| 순간 | 지금 | 비고 |
|---|---|---|
| 결과 탭 닫기 · 다른 탭 닫기 · 오른쪽 닫기 | ✅ 묻는다 — "미적용 편집이 있는 결과 탭 N개 — 닫으면 편집을 버립니다" → [닫고 편집 버리기] / [취소] | `rclose_ask` · `rclose_pick` · 편집 없는 탭은 묻지 않고 바로 닫힘 |
| 같은 탭에서 다시 실행(결과 교체) | 기존 규칙(§5 · 87 §12) | 이 절에서 바꾸지 않음 |
| 결과 탭 상한 넘침으로 오래된 탭이 밀려남 | ☐ 아직 묻지 않음 | T-507 남음 |
| 편집기 탭이 닫히며 딸린 결과 탭이 함께 사라짐 | ✅ 11-22 — **한 번 더 닫기 확인**: 첫 닫기(탭 × · Ctrl+W · 띠 = 전부 `close_tab_guarded`)는 막고 상태줄 "N result tab(s) of this tab have unapplied edits - close the tab again to discard them." · 같은 탭을 한 번 더 닫으면 버리고 닫힘 | `editor_result_dirty` · `StTabCloseResultDirty` · V1 `tab-close-rdirty` 11/0 · [journal 11-22 §12](journal/2026-11-22.md) · 앱 종료 · 프로젝트 닫기 때는 아직 묻지 않음(T-507 남음) |

- 자체 시험 = 기동 명령 `result.tab.close` 뒤 `rclose.discard` · `rclose.cancel`(접두 `rclose.`) · V1 = SQLite 표 · `grid.edit.set` 1칸 → 팝업 · 취소 = 탭과 편집 유지 · 버리기 = 닫힘 · 편집 없음 = 바로 닫힘 · [journal 11-21 §27](journal/2026-11-21.md).

## 17. 생성(계산) 컬럼 칸 잠금(12-02 · T-537 · 8693b121)

- 키 조회(`Cmd::Keys`)가 생성 컬럼 이름도 함께 가져온다(`KeyInfo.generated` ← `nsql_catalog::generated_columns` = `col_extras`의 `G` · 구조 편집기 잠금과 같은 원천 · 테이블당 1회 · 키 캐시에 같이 든다).
- 그리드는 그 컬럼을 읽기 전용 칸으로 잠근다(`GridEdit::lock_generated` → `spec.read_only` + `ColMeta.generated`) — 편집 거절 + 상태줄 `Msg::StGeGenerated` · UPDATE의 SET · INSERT 열(행 추가 · 행 복제)에서 제외.
- 읽지 못하면 빈 목록 = 종전대로(서버가 거부 → §14 롤백).
- identity 컬럼은 잠그지 않는다(`BY DEFAULT`는 쓸 수 있음 · `ALWAYS`/SQL Server identity의 UPDATE는 서버 오류 → 롤백).
- 시험 = 단위 `generated_column_cells_are_locked` · V1 `grid-generated`(SQLite VIRTUAL · STORED) · [journal 12-02 §2](journal/2026-12-02.md).

## 부록 A. 업계 조사 — 날짜 셀 "지금" 넣기(10-13 협업 · 전문 출처 = 조사 당시 target/date-now-survey-1013.md)

| 제품 | '지금/오늘' 넣는 법 | 근거 |
|---|---|---|
| Excel | **Ctrl+;** 날짜 · **Ctrl+Shift+;** 시각 · 일시 = 둘을 공백으로 이어서 · 정적 값(갱신 = TODAY()/NOW()) | support.microsoft.com 키보드 바로 가기(공식) |
| Google Sheets | Ctrl+; · Ctrl+Shift+; · **Ctrl+Alt+Shift+; = 날짜와 시각** | Google 문서 편집기 도움말(공식) |
| Access | Date Picker → **Today** · Ctrl+; · Ctrl+Shift+: · 기본값 =Date()/=Now() | support.microsoft.com(공식) |
| DBeaver | 21.3.3부터 날짜 편집기 달력 UI · "지금으로" 메뉴·키는 문서에 없음(Set to NULL · Set to default뿐) | dbeaver.com/docs/dbeaver/Data-Viewing-and-Editing/ · dbeaver.io 21.3.3 |
| DataGrip | date picker · '지금' = 우클릭 Edit as SQL Expression(`NOW()`·`CURRENT_TIMESTAMP` DB 계산) · Set DEFAULT Ctrl+Alt+D | jetbrains.com/help/datagrip/cells.html |
| TablePlus | 우클릭 ▸ Set ▸ NOW() | 공식 GitHub 이슈의 사용자 보고(추정) |
| Navicat | 열 타입별 Date/Time/DateTime 편집기 · '지금' 메뉴는 매뉴얼에 없음 | Navicat 16 매뉴얼 PDF |
| HeidiSQL | 우클릭 ▸ Insert value ▸ Date and time · Ctrl+F2 함수 모드 `NOW()` | 개발자 포럼(추정) |
| Toad | 달력 Now 버튼 · sysdate 버튼 · 셀에 `sysdate` 입력 | Quest 포럼·직원 답변(추정) |
| PL/SQL Developer | DATE 셀 버튼 → 달력(오늘 강조) · Today/Now 없음 | 12.0 User's Guide |
| SSMS · SQL Developer | 확인 못 함 | — |

관찰 = 스프레드시트 계열은 Ctrl+;/Ctrl+Shift+; 관례 · DB 도구는 우클릭 메뉴 + 서버 계산 식 · 날짜/시간/타임스탬프 구분은 대부분 열 타입 · 소수 초 전용 키는 어디에도 없음 → 우리 설계 = 엑셀 키 + 열 타입·정밀도 판정 + 메뉴 5항목(서버 시각 포함).
