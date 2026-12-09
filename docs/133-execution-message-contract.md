# 133 — 실행 계층 메시지 규약(`Cmd` · `ConnOutcome` · `RunEvent` · `TestResult`)

> 2026-12-09 · T-68 · 협업 초안(코드 읽기)
> 📐 **현황 문서(코드에서 읽은 사실의 표) + 규칙 제안(§6-3 · "제안" 표시분은 미확정)** · 출발 = [30 §3-F](30-architecture-patterns.md)("워커 `Cmd/ConnOutcome/RunEvent` 셋이 각각 자람") · 정렬 대상 = `nsql-abi`(D-347 · D-350 · T-27) · 세션 통제 = [52 §3](52-session-modes.md) · 시간 단계 = [26](26-performance-architecture.md).
> 줄 번호는 12-09 작업 트리 기준이다(코드가 바뀌면 어긋난다 — 이름으로 다시 찾는다). 경로 줄임: `worker.rs` = `crates/nexa-sql/src/worker.rs` · `run/lib.rs` = `crates/nsql-run/src/lib.rs` · `sessions.rs` = `crates/nexa-sql/src/sessions.rs` · `events.rs` = `crates/nexa-sql/src/app/events.rs` · `session.rs` = `crates/nexa-sql/src/app/session.rs` · `explorer.rs` = `crates/nexa-sql/src/explorer.rs` · `abi/lib.rs` = `crates/nsql-abi/src/lib.rs`.

## 1. 목적 · 범위

GUI(`nexa-sql`)의 UI 스레드와 DB 워커 스레드가 주고받는 메시지 형을 한 곳에 적는다 — 변형 목록 · 보내는 쪽/받는 쪽 · 큐 소유 · 순서 불변식 · 버전 규약.
새 변형을 더할 때 "어느 채널에 · 누가 받고 · 끝 신호는 무엇인가"를 이 표에서 먼저 정하게 하려는 것이다.

| 범위 안 | 범위 밖 |
|---|---|
| 세션 워커 채널 여섯(`Cmd` · `RunEvent` · `ConnOutcome` · 완료 신호 `Option<String>` · `InputReply` · `PwReply`) | AI · 건강 판정(`probe`) · 드라이버 관리자 · 파일 작업 등 다른 스레드의 채널(각 기능 문서) |
| 접속 테스트 채널(`TestResult`)과 그 원천 `TestReport` | 확장 드라이버 ABI의 함수표 · 코덱 상세([22 §0](22-driver-extensions.md) · `abi/lib.rs`) |
| 탐색기 메타 세션 요청/응답(`Req` · `Resp`) = 변형 이름 · 채널 · 소유만 | `Req` · `Resp` 변형별 실어 나르는 값(탐색기 문서 몫 · §7) |
| CLI(`nsql`)에서의 `RunEvent`(채널 없이 콜백) | CLI 내부 열거형(`FetchCmd` 등) |

메시지 형 개수(코드에서 센 값): `Cmd` 25 · `ConnOutcome` 21(12-10 · T-284 `Distinct` 각 +1) · `RunEvent` 23 · `FetchStop` 4 · `InputReply` 2 · `PwReply` 2 · `TestResult` 구조체 필드 3(상태 2) · `TestReport` 구조체 필드 4 · `Req` 33 · `Resp` 26.

## 2. 변형 목록

### 2-1. `Cmd` — UI → 워커(24)

정의 = `worker.rs:30`(`pub(crate) enum Cmd`). "통제" 칸 = `Cmd::is_control()`이 참인 변형(`worker.rs:164`~`177` · 아홉). 통제가 아닌 열다섯은 문지기 증표가 있어야 보낸다(§5).

| # | 변형 | 실어 나르는 값(요지) | 뜻 | 통제 | 답(코드에서 확인한 것) | 정의 |
|---|---|---|---|---|---|---|
| 1 | `Connect(String)` | 접속 문자열 또는 프로필 이름 | 실행 인자 경로의 접속 · 접속 전 끝점 판정 뒤 `Runner::connect` | — | `RunEvent`(러너가 냄) + 완료 신호(`worker.rs:2121`) | `worker.rs:32` |
| 2 | `ConnectSpec` | `spec` · `reconnect_same` | 접속 패널이 조립한 스펙으로 접속 · 같은 서버면 세션 유지 | — | `ConnOutcome::Connected`(같은 서버 유지 = `worker.rs:1146`) 등 + 완료 신호(`worker.rs:1147` · `1262`) | `worker.rs:36` |
| 3 | `Disconnect` | 없음 | 커서 닫기 · 커밋 시도 · 세션 버림 | 통제 | `RunEvent::Disconnected` + `ConnOutcome::Disconnected` + 완료 신호(`worker.rs:2082`~`2084`) | `worker.rs:40` |
| 4 | `KillSession` | 없음 | 자체 시험 훅 — 세션 객체만 떨어뜨리고 재접속 원천은 남김 | 통제 | `RunEvent::Message` 한 줄 · 완료 신호 없음(`worker.rs:2063`~`2072`) | `worker.rs:44` |
| 5 | `Keys` | `key` · `schema` · `table` | 테이블 키(PK · 유니크) 조회 | — | `ConnOutcome::Keys`(`worker.rs:1768`) | `worker.rs:46` |
| 6 | `Rebuild` | `script`(`RebuildScript`) | SQLite 테이블 재생성 묶음 | — | `ConnOutcome::Rebuilt`(`worker.rs:1796`) | `worker.rs:54` |
| 7 | `Apply` | `key` · `stmts` · `pre` · `refetch` · `refetch_batches` | 그리드 편집 적용(한 트랜잭션 · 사전 검사) | — | `ConnOutcome::Applied`(`worker.rs:1867`) | `worker.rs:58` |
| 8 | `Import` | `key` · `path` · `spec` | 파일 → 표 대량 적재 · 취소 = `spec.cancel` 깃발 | — | `ImportProgress`(`worker.rs:1896`) … `ImportDone`(`worker.rs:1908`) | `worker.rs:72` |
| 9 | `SharedVars(Vec<VarState>)` | 연결 공유 층 변수 전체 | 층을 통째로 바꿈 · DB로 가는 것 없음 | 통제 | 없음(`worker.rs:2320`) | `worker.rs:78` |
| 10 | `GlobalVars(Vec<VarState>)` | 앱 전역 층 변수 전체 | 층을 통째로 바꿈 | 통제 | 없음(`worker.rs:2324`) | `worker.rs:80` |
| 11 | `GlobalMacros(Vec<(String, String)>)` | 치환 변수 전역 층 | 층을 통째로 바꿈 | 통제 | 없음(`worker.rs:2328`) | `worker.rs:82` |
| 12 | `FixedVars(Vec<(String, String)>)` | 프로필 층(읽기 전용) | 접속 뒤 호스트가 한 번 줌 | 통제 | 없음(`worker.rs:2336`) | `worker.rs:84` |
| 13 | `DefineMode(String)` | `&` 치환 모드(auto · on · off) | 엔진 설정만 바꿈 | 통제 | 없음(`worker.rs:2059`) | `worker.rs:86` |
| 14 | `Commit` | 없음 | 수동 커밋 모드의 커밋(재접속하지 않음) | — | `RunEvent::Message` 또는 `Error` + 완료 신호(`worker.rs:2036`~`2046`) | `worker.rs:88` |
| 15 | `Rollback` | 없음 | 롤백(같은 갈래) | — | 위와 같음(`worker.rs:1999`) | `worker.rs:89` |
| 16 | `CloseCursor` | 없음 | 열린 서버 커서를 닫음(DB 왕복이라 통제가 아님) | — | 없음 — 완료 신호 · 응답 모두 보내지 않음(`worker.rs:2050`~`2054`) | `worker.rs:92` |
| 17 | `ExportStream` | `key` · `sql` · `path` · `format` · `null` · `cancel` | 결과 → 파일 스트리밍 내보내기 | — | `ExportProgress`(`worker.rs:1954`) … `ExportDone`(`worker.rs:1984`) | `worker.rs:95` |
| 18 | `SetUnit(String)` | 작업 단위(DB 또는 스키마) | 세션을 조용히 맞춤(`set_option("schema")`) | — | `RunEvent::DbChanged` 또는 `Warning` · 완료 신호 없음(`worker.rs:1988`~`1998`) | `worker.rs:105` |
| 19 | `Autocommit(bool)` | 켬/끔 | 러너 설정만 바꿈 | 통제 | 없음(`worker.rs:2055`) | `worker.rs:107` |
| 20 | `Run` | `src` · `preflight` · `max_rows` · `vars` · `defines` · `intrinsic` · `whole` · `hold` · `refresh_vars` | 스크립트 실행(주 경로) | — | `RunEvent` 흐름 + 완료 신호(`worker.rs:2312`) · 필요하면 `Broken` 또는 `Alive`(`worker.rs:2300` · `2309`) | `worker.rs:108` |
| 21 | `Explain` | `stmt` · `analyze` | 실행 계획 검토 — 결과 집합 둘로 돌려줌 | — | `RunEvent::Begin` … + 완료 신호(`worker.rs:1329`) | `worker.rs:131` |
| 22 | `FetchPage` | `key` · `sql` · `offset` · `limit` · `budget_bytes` · `strict` · `strict_all` · `confirm` | 추가 페치 · 전체 조회(`limit` 0) | — | `Requery` · `FetchProgress` · `Batch`(진행) … `Page`(끝 · `worker.rs:1706`) | `worker.rs:136` |
| 23 | `Count` | `key` · `sql` | `SELECT COUNT(*)` 래핑 | — | `ConnOutcome::Count`(`worker.rs:1742`) | `worker.rs:154` |
| 23b | `Distinct`(12-10 · T-284) | `key` · `col` · `sql` · 상한 | 값 목록의 서버 읽기 `SELECT DISTINCT` 래핑(건수 세기와 같은 aux) | — | `ConnOutcome::Distinct`(`worker.rs:1789`) | `worker.rs:159` |
| 24 | `Quit` | 없음 | 커서 닫기 · 커밋 시도 뒤 워커 루프 종료 | 통제 | 없음 — 루프가 끝남(`worker.rs:2340`~`2346` · `2349`) | `worker.rs:157` |

### 2-2. `ConnOutcome` — 워커 → UI(20)

정의 = `worker.rs:182`. 머리 주석 = "접속 계열 명령의 결과 — 접속 패널 상태줄의 원천(실행 이벤트와 분리)"(`worker.rs:180`). 지금은 접속 말고도 **보조 요청의 답과 진행**을 함께 싣는다(아래 "갈래" 칸).

| # | 변형 | 실어 나르는 값(요지) | 뜻 | 갈래 | 정의 |
|---|---|---|---|---|---|
| 1 | `Connected(String)` | 접속 설명(비밀번호 가림) | 접속 성공 | 접속 | `worker.rs:183` |
| 2 | `ConnectFailed(String)` | 오류 글 | 접속 실패 | 접속 | `worker.rs:184` |
| 3 | `DriverInstall` | `id` · `stage` · `done` · `total` | 접속 중 드라이버 자동 설치 진행(D-350) | 접속(진행) | `worker.rs:186` |
| 4 | `Disconnected` | 없음 | 해제됨(명령 · 패닉 뒤) | 접속 | `worker.rs:192` |
| 5 | `PasswordNeeded` | `target` · `rejected` | 비밀번호를 한 번 묻는다 — 답 = `PwReply` | 접속(되묻기) | `worker.rs:194` |
| 6 | `SessionId(String)` | 서버 쪽 세션 식별자 | 라이브 모니터 · 막힘 감지의 열쇠 | 접속 | `worker.rs:200` |
| 7 | `Keys(String, Option<KeyInfo>)` | 요청한 테이블 표기 · 키 정보 | `Cmd::Keys`의 답 | 보조 답 | `worker.rs:202` |
| 8 | `Broken` | `reason` · `endpoint` | 끊김 확인(끝점 층 또는 세션 층) | 생존 | `worker.rs:205` |
| 9 | `Rebuilt` | `rep`(`RebuildReport`) | `Cmd::Rebuild`의 답 | 보조 답 | `worker.rs:210` |
| 10 | `Applied` | `key` · `rep` · `refetched` | `Cmd::Apply`의 답 + 행 단위 재조회 결과 | 보조 답 | `worker.rs:214` |
| 11 | `ImportProgress` | `key` · `rows` · `secs` | 적재 진행(200 ms 간격) | 진행 | `worker.rs:220` |
| 12 | `ImportDone` | `key` · `result` | 적재 끝 | 보조 답(끝) | `worker.rs:226` |
| 13 | `ExportProgress` | `key` · `rows` · `secs` | 내보내기 진행(200 ms 간격) | 진행 | `worker.rs:231` |
| 14 | `ExportDone` | `key` · `path` · `result` | 내보내기 끝 | 보조 답(끝) | `worker.rs:236` |
| 15 | `Page` | `key` · `offset` · `all` · `result` · `stop` · `replace` · `via_cursor` | `Cmd::FetchPage`의 답 · 전체 조회의 닫는 사건 | 보조 답(끝) | `worker.rs:243` |
| 16 | `Requery` | `key` · `offset` · `limit` | 커서가 없어 새 SQL을 보내기 직전 알림 | 진행 | `worker.rs:255` |
| 17 | `FetchProgress` | `key` · `rows` · `bytes` | 전체 조회 진행(배치마다) | 진행 | `worker.rs:262` |
| 18 | `Batch` | `key` · `rs` · `rows` · `bytes` | 전체 조회의 배치 하나(증분 표시) · 마지막은 빈 `Page { all: true }`가 닫음 | 진행 | `worker.rs:269` |
| 19 | `Count` | `key` · `result` | `Cmd::Count`의 답 | 보조 답 | `worker.rs:276` |
| 19b | `Distinct`(12-10 · T-284) | `key` · `col` · `result`(값 한 열 · 상한에서 잘림) | `Cmd::Distinct`의 답 | 보조 답 | `worker.rs:288` |
| 20 | `Alive` | 없음 | 끊김이었던 세션이 다시 살아 있음 | 생존 | `worker.rs:281` |

`Page.stop`에 실리는 `FetchStop`(4 · `worker.rs:713`): `Budget`(`worker.rs:715`) · `Cancelled`(`717`) · `CursorGone`(`719`) · `AskRefetch`(`721`).

### 2-3. `RunEvent` — 러너 → 호스트(23)

정의 = `run/lib.rs:253`(`pub enum RunEvent` · `#[derive(Debug)]`). GUI와 CLI가 같은 형을 받는다(§3).

| # | 변형 | 실어 나르는 값(요지) | 뜻 | 정의 |
|---|---|---|---|---|
| 1 | `Begin` | `index` · `line` · `summary` · `server` · `text` | 항목 실행 시작 · `server` = 서버로 가는 항목인가 | `run/lib.rs:256` |
| 2 | `ResultSet` | `index` · `rs` · `elapsed` · `more` · `label` | 조회 결과 · `more` = 페치 상한에서 잘림 | `run/lib.rs:268` |
| 3 | `ConnectionClosed` | 없음 | 다시 접속하려다 기존 접속을 잃음(바로 뒤에 `Error`) | `run/lib.rs:278` |
| 4 | `InputNeeded` | `needs` | 실행 전에 값이 필요한 입력 — 러너가 내지 않고 **호스트 워커가 자기 채널에 싣는다**(`run/lib.rs:279`~`280` · `worker.rs:2190`) · 답 = `InputReply` | `run/lib.rs:281` |
| 5 | `Vars` | `local` · `shared` · `global` · `changed` · `defines` · `defines_shared` · `defines_global` | 변수 표가 바뀜(실행 하나가 끝날 때 한 번 · 바뀐 것이 있을 때만) | `run/lib.rs:287` |
| 6 | `ReadTxEnded` | `index` · `deferred` | 변경 없는 트랜잭션을 러너가 끝냄 | `run/lib.rs:301` |
| 7 | `CallTxClean` | `index` | 호출 문장 뒤 미커밋 변경 없음 | `run/lib.rs:308` |
| 8 | `CallTxDirty` | `index` | 호출 문장 뒤 미커밋 변경 남음 | `run/lib.rs:314` |
| 9 | `Done` | `index` · `rows_affected` · `elapsed` · `delivery` | DML/DDL 완료 | `run/lib.rs:318` |
| 10 | `Print` | `pairs` | `PRINT` — 이름 · 값 | `run/lib.rs:326` |
| 11 | `VarList` | `vars` | 인자 없는 `VARIABLE` — 이름 · 타입 | `run/lib.rs:330` |
| 12 | `Message(String)` | 글 | 서버 메시지 · 엔진 정보 | `run/lib.rs:334` |
| 13 | `ConnType(String)` | 정규화된 유형 값 | 서버 유형 임시 지정(`CONNTYPE`) | `run/lib.rs:337` |
| 14 | `ShowConn` | 없음 | `SHOW CONN` — 호스트가 접속 정보를 씀 | `run/lib.rs:339` |
| 15 | `DbChanged(String)` | 현재 DB | `USE db` 성공 · `Cmd::SetUnit` 성공(`worker.rs:1991`) | `run/lib.rs:341` |
| 16 | `Warning(String)` | 글 | 눈에 띄어야 하는 안내 | `run/lib.rs:343` |
| 17 | `DriverLimits` | `driver` · `limits` · `at_connect` | 드라이버 제약 안내 | `run/lib.rs:346` |
| 18 | `Connected` | `description` · `dialect` · `schema` · `database` · `autocommit` | 접속됨(러너 관점) | `run/lib.rs:351` |
| 19 | `Disconnected` | 없음 | 해제됨(스크립트 `DISCONNECT` · `Cmd::Disconnect` · 패닉 뒤) | `run/lib.rs:362` |
| 20 | `Error` | `index` · `line` · `error`(`DbError`) | 항목 오류 | `run/lib.rs:363` |
| 21 | `Held` | `stmts` · `total_rows` · `at_commit` · `remaining` | 운영 보류 — 변경이 커밋되지 않고 열려 있음 | `run/lib.rs:370` |
| 22 | `Timing` | `index` · `timeline` | 항목 하나의 단계별 소요 — "결과 이벤트 뒤에 온다"(`run/lib.rs:376`) | `run/lib.rs:377` |
| 23 | `Binds` | `index` · `binds` | 실행 **직전**의 바인드 매핑 · 바인드 없는 문장은 내지 않음(`run/lib.rs:382`~`383`) | `run/lib.rs:384` |

`Timing.timeline` = `nsql_core::Timeline`(`crates/nsql-core/src/lib.rs:566`) · 단계 = `Stage`(`crates/nsql-core/src/lib.rs:507`) — 26의 계측 원칙(문자열 포맷은 표시 시점에만 · 항목당 1개)이 이 변형으로 실린다([26](26-performance-architecture.md) 68행 · 75행).

### 2-4. `TestResult` · `TestReport` — 접속 테스트

`TestResult`는 열거형이 아니라 **구조체**다(`worker.rs:2388`). 상태는 `stage` 필드로 둘을 가른다.

| 필드 | 형 | 뜻 | 정의 |
|---|---|---|---|
| `name` | `String` | 어느 프로필의 테스트인가(여러 테스트가 섞여도 각자 자리에 · `events.rs:233`) | `worker.rs:2389` |
| `outcome` | `Result<(String, String), String>` | Ok = (설명 · 소요 초 글) · Err = 메시지 | `worker.rs:2391` |
| `stage` | `Option<String>` | Some = 아직 결과가 아닌 **진행 틱**(드라이버 설치 단계 글 · `outcome`은 무시) · None = 결과 | `worker.rs:2393` |

| 상태 | 만드는 곳 | 받는 쪽 처리 |
|---|---|---|
| 진행 틱(`stage: Some`) | `worker.rs:2422` | 상태줄 · 접속 창 베일 글만 바꾸고 계속(`events.rs:237`~`241`) |
| 결과(`stage: None`) | `worker.rs:2465` | 시도 하나 끝(`attempt_done`) · 로그 · 표식(`events.rs:242`~`265`) |

`TestReport`(`run/lib.rs:629` · 필드 4 = `description` · `dialect` · `session` · `elapsed`)는 `nsql_run::test_connection`(`run/lib.rs:642`)의 반환값이다 — 채널을 타지 않는다. GUI는 그것을 `TestResult.outcome`의 글 둘로 바꿔 싣고(`worker.rs:2430`~`2439`), CLI는 같은 함수를 직접 부른다(주석 `run/lib.rs:641`).

### 2-5. 같은 세션 워커에 딸린 나머지 채널

| 형 | 변형 · 값 | 뜻 | 정의 |
|---|---|---|---|
| 완료 신호 `Option<String>` | `None` = 오류 없이 끝 · `Some(글)` = 상태줄에 낼 요약(오류 수 · 입력 취소) | "명령 완료 신호(상태 메시지 옵션)" — 세션의 `busy`를 푸는 유일한 신호(§5) | `worker.rs:768`~`769` |
| `InputReply`(2) | `Values(Vec<(InputKind, String, String, Option<VarType>)>)` · `Cancel` | 입력 창의 답 · 빈 목록 = 건너뛰기 | `worker.rs:737` |
| `PwReply`(2) | `Value(Secret)` · `Cancel` | 비밀번호 입력 창의 답 · 값은 접속에 한 번 쓰고 덮어씀 | `worker.rs:753` |

채널이 아닌 공유 상태(같은 손잡이 `Handle`에 든다): 전체 조회 취소 깃발 `cancel_fetch: Arc<AtomicBool>`(`worker.rs:765`) · 실행 중 문장의 취소 핸들 칸 `cancel_run: Arc<Mutex<Option<Arc<dyn CancelHandle>>>>`(`worker.rs:767`) · 워커 안의 실행 세대 `run_seq: Arc<AtomicU64>`(`worker.rs:836`).

### 2-6. 탐색기 메타 세션 `Req`(33) · `Resp`(26)

세션 워커와 **다른 채널 · 다른 스레드**다(파일 안 비공개 열거형). 이름과 줄만 싣는다(값 상세 = §7).

| 형 | 변형(정의 줄) |
|---|---|
| `Req`(`explorer.rs:313`) | `Open`(314) · `Close`(320) · `Suspend`(322) · `NetChanged`(324) · `Prepare`(327) · `Schemas`(331) · `Objects`(336) · `Databases`(345) · `UseDb`(350) · `Sizes`(355) · `SizeOne`(364) · `DbSizes`(371) · `Index`(375) · `Search`(384) · `SearchStop`(394) · `NamesSeed`(398) · `NamesUpdate`(404) · `Columns`(410) · `SubItems`(418) · `GenSql`(425) · `Details`(430) · `Comments`(438) · `SchemaComments`(443) · `ColumnsMeta`(450) · `ObjectsMeta`(465) · `DictMeta`(473) · `DetailMeta`(477) · `TableEdit`(483) · `Args`(492) · `Source`(497) · `Live`(514) · `Blockers`(519) · `Watermark`(524) |
| `Resp`(`explorer.rs:644`) | `Health`(646) · `Opened`(652) · `Databases`(658) · `Schemas`(663) · `Objects`(670) · `Index`(676) · `Sizes`(684) · `SizeOne`(692) · `DbSizes`(700) · `Hits`(705) · `Columns`(710) · `SubItems`(716) · `GenSql`(721) · `Details`(726) · `Comments`(732) · `SchemaComments`(738) · `ColumnsMeta`(745) · `ObjectsMeta`(752) · `DictMeta`(758) · `DetailMeta`(762) · `TableEdit`(768) · `Args`(775) · `Source`(780) · `Live`(791) · `Blockers`(795) · `Watermark`(799) |

`Resp::Health` · `Resp::Opened`에는 세대 번호 `gen: u64`가 실린다(`explorer.rs:647` · `653`) · 메타 스레드도 `cur_gen`을 든다(`explorer.rs:1534`) — 나머지 변형의 세대 필드 유무는 미확인(§7).

## 3. 보내는 쪽 / 받는 쪽

스레드 이름은 코드의 `Builder::name` 그대로다.

| 메시지 | 만드는 쪽(스레드 · 함수) | 받는 쪽(스레드 · 함수) | 채널 | 깨우는 방법 |
|---|---|---|---|---|
| `Cmd` | UI 스레드 · `Sess::submit`(`sessions.rs:391`) · `Sess::control`(`sessions.rs:397`) → `Handle::dispatch`(`worker.rs:777`) | `nsql-worker`(`worker.rs:838`) · `while let Ok(cmd) = rx.recv()`(`worker.rs:1134`) | `mpsc::channel::<Cmd>()`(`worker.rs:824`) | 받는 쪽이 막힌 채 기다림(`recv`) |
| `RunEvent` | `nsql-worker` · `emit` 클로저(`worker.rs:1021`~`1030`) · 서버 메시지 싱크(`worker.rs:998`~`1007` = `RunEvent::Message`) | UI 스레드 · `App::drain_events`(`events.rs:1079` · `try_recv`) | `mpsc::channel::<RunEvent>()`(`worker.rs:825`) | 보낼 때마다 `wake()` = `EventLoopProxy<Wake>::send_event(Wake)`(`session.rs:1217`~`1219` · `main.rs:1881`~`1883`) |
| `ConnOutcome` | `nsql-worker` · `ctx_tx.send`(명령 갈래 곳곳) · 접속 여는 자리 `opener`(`worker.rs:852` · `944`) · 진행 콜백(`worker.rs:1896` · `1954`) | UI 스레드 · `App::drain_conn`(`events.rs:267` · `try_recv`) | `mpsc::channel::<ConnOutcome>()`(`worker.rs:827`) | `wake_now()`(`worker.rs:989`~`996`) — 보낸 뒤 따로 부른다 |
| 완료 신호 `Option<String>` | `nsql-worker` · `dtx.send`(명령 갈래 끝) | UI 스레드 · `drain_events` 끝(`events.rs:1345` · `try_recv`) | `mpsc::channel::<Option<String>>()`(`worker.rs:826`) | `wake_now()` |
| `InputReply` | UI 스레드 · `Handle::input`(`worker.rs:787` · 부르는 곳 `crates/nexa-sql/src/app/run.rs:568` · `573` · `events.rs:1165`) | `nsql-worker` · `Cmd::Run` 갈래 안에서 `input_rx.recv()`(`worker.rs:2192`) | `mpsc::channel::<InputReply>()`(`worker.rs:828`) | 받는 쪽이 막힌 채 기다림 |
| `PwReply` | UI 스레드 · `Handle::password`(`worker.rs:782` · 부르는 곳 `crates/nexa-sql/src/app/run.rs:547` · `552`) | `nsql-worker` · `opener` 안에서 `pw_rx.recv()`(`worker.rs:951`) | `mpsc::channel::<PwReply>()`(`worker.rs:829`) | 받는 쪽이 막힌 채 기다림 |
| `TestResult` | `nsql-test:<이름>`(`worker.rs:2405`~`2406` · 요청마다 스레드 하나) | UI 스레드 · `drain_conn` 첫머리(`events.rs:234` · `try_recv`) | `mpsc::channel::<worker::TestResult>()`(`main.rs:1892`) — 보내는 끝을 테스트마다 복제(`crates/nexa-sql/src/app/connwin.rs:166`) | 결과 = `wake()`(`worker.rs:2470`) · **진행 틱은 `wake`를 부르지 않는다**(`worker.rs:2422`~`2426` · §7) |
| 취소(채널 아님) | UI 스레드 · `Handle::cancel_fetch`(`worker.rs:792`) · `Handle::cancel_run`(`worker.rs:798`) → 서버 취소는 `nsql-cancel` 스레드(`worker.rs:806`~`810`) | `nsql-worker`가 배치 사이에 깃발을 봄(`worker.rs:1441` · `1643`) · 드라이버 | `AtomicBool` · `Mutex` 칸 | 없음(폴링 · 드라이버 취소) |
| 문장 타임아웃(채널 아님) | `nsql-stmt-timeout`(`worker.rs:2219`~`2227`) | 드라이버 취소 핸들 | 실행 세대 `run_seq` 비교(`worker.rs:2223`) | 없음 |
| `Req` | UI 스레드 · `Explorer`의 `tx` · `tx_bg` | `nsql-explorer` · `nsql-explorer-bg`(`explorer.rs:2720`~`2726` · `meta_thread` `explorer.rs:1527`) | 요청 채널 둘(`explorer.rs:2708`~`2709`) | 받는 쪽이 막힌 채 기다림(추정 — `meta_thread` 루프 본문은 읽지 않았다) |
| `Resp` | 두 메타 스레드(응답 보내는 끝을 복제 · `explorer.rs:2711`) | UI 스레드 · `explorer.rs:4482`(`try_recv`) | 응답 채널 하나(`explorer.rs:2710`) | `wake` 클로저(`explorer.rs:2712`~`2718`) |
| `RunEvent`(CLI) | 주 스레드 · `Runner::run_script` 등이 `emit: &mut dyn FnMut(RunEvent)`을 부름(`run/lib.rs:2679`~`2684`) | 같은 스레드 · `crates/nsql-cli/src/main.rs:1546`(`fn handle`) | 채널 없음(콜백) | 해당 없음 |

UI 쪽 수거는 한 곳으로 모인다: 사용자 사건 `Wake`(`main.rs:190`) → `user_event`(`crates/nexa-sql/src/app/event_loop.rs:230`) → `drain_all`(`session.rs:478`) → 지금 세션 `drain_events` + 물러나 있는 세션(`parked`)마다 `with_sess(id, drain_events)`(`session.rs:479`~`483`). `Wake`는 값이 없는 표식이라 "무엇이 왔는가"는 싣지 않는다 — 받는 쪽이 모든 채널을 훑는다.

한 번의 수거 안에서의 순서(코드 순서 그대로): ① `TestResult`(`events.rs:234`) → ② `ConnOutcome`(`events.rs:267`) → ③ 프로브(`events.rs:1078`) → ④ `RunEvent`(`events.rs:1079`) → ⑤ 완료 신호(`events.rs:1345`).

## 4. 큐 소유권

| 큐 | 만드는 곳 | 보내는 끝의 주인 | 받는 끝의 주인 | 수명 | 닫히는 때 | 상한 · 배압 |
|---|---|---|---|---|---|---|
| `Cmd` | `worker::spawn`(`worker.rs:824`) | `Handle.tx`(`worker.rs:759`) → `Sess.worker`(`sessions.rs:60`) | 워커 스레드 클로저 | 세션(`Sess`) — 단, 해제 때 워커째 바꾼다(아래) | `Handle`이 버려지면 `recv`가 실패해 루프가 끝남(`worker.rs:1134`) · 또는 `Cmd::Quit`(`worker.rs:2349`) | 큐 자체는 상한 없음(`std::sync::mpsc::channel`) · 들어가는 양은 호스트의 문지기가 막는다(§5) |
| `RunEvent` | `worker::spawn`(`worker.rs:825`) | 워커 스레드(`emit` · 싱크가 복제본을 듦) | `Sess.events`(`sessions.rs:61`) | 세션 | `Sess`가 버려지면 워커의 `send`가 실패 — 결과를 버림(`let _ =` · `worker.rs:1025`) | 상한 없음 · 배압 없음 |
| `ConnOutcome` | `worker::spawn`(`worker.rs:827`) | 워커 스레드(`ctx_tx` · `opener`와 진행 콜백이 복제본을 듦) | `Handle.conn`(`worker.rs:771`) | 세션 | 위와 같음 | 상한 없음 · 진행 사건은 보내는 쪽이 간격을 둔다(적재 · 내보내기 200 ms · `worker.rs:219` · `230` 주석) |
| 완료 신호 | `worker::spawn`(`worker.rs:826`) | 워커 스레드(`dtx`) | `Handle.done`(`worker.rs:769`) | 세션 | 위와 같음 | 상한 없음 |
| `InputReply` | `worker::spawn`(`worker.rs:828`) | `Handle.input_tx`(`worker.rs:763`) | 워커 스레드 | 세션 | `Handle`이 버려지면 기다리던 `recv`가 실패 = 취소로 처리(`worker.rs:2194`) | 상한 없음 · 묻기 전에 밀린 답을 비운다(`worker.rs:2189`) |
| `PwReply` | `worker::spawn`(`worker.rs:829`) | `Handle.pw_tx`(`worker.rs:761`) | 워커 스레드(`opener`) | 세션 | 위와 같음 = 취소 오류(`worker.rs:953`) | 상한 없음 · 묻기 전에 밀린 답을 비운다(`worker.rs:943`) |
| `TestResult` | `main`(`main.rs:1892`) | `App.tests_tx`를 테스트 스레드마다 복제 | `App.tests_rx` | 앱 | 앱 종료 | 큐 상한 없음 · 동시에 도는 시도 수는 `attempts_inflight < attempts_max`로 막는다(`crates/nexa-sql/src/app/connwin.rs:148`) |
| `Req` ×2 · `Resp` | `Explorer::spawn_meta`(`explorer.rs:2708`~`2710`) | `Explorer.tx` · `tx_bg` / 메타 스레드 둘 | 메타 스레드 둘 / `Explorer.rx` | 탐색기의 한 접속 — 해제 때 `Req::Close`를 남기고 채널 셋과 스레드 둘을 새로 만든다(`explorer.rs:3810`~`3815`) | 옛 보내는 끝이 버려질 때 | 미확인(§7) |

워커 스레드 수의 상한 = 전용 세션 수 상한 `session.max_private`(`session.rs:430` · `434`) — [52 §9](52-session-modes.md)의 부하원 줄과 같다.

**워커째 바꾸기**: 접속 해제(`disconnect_current`)는 옛 워커에 `Cmd::Disconnect`를 남기고 새 워커를 만들어 손잡이를 갈아 끼운다(`session.rs:1447`~`1448`) — 응답 없는 서버에 갇힌 앞 명령을 기다리지 않으려는 것이다(주석 `session.rs:1223`~`1227`). 옛 워커가 늦게 보내는 사건은 받는 끝이 사라진 채널로 가서 버려진다(같은 주석). `spawn_worker`를 부르는 자리는 다섯이다(`session.rs:176` · `447` · `1026` · `1448` · `1585`).

**세션 거두기**: 닫는 중인 세션은 (막혀 있으면 `cancel_run`) → `control(Disconnect)` → `control(Quit)` 순으로 보낸 뒤 목록에서 뺀다(`session.rs:524`~`531`).

## 5. 순서 · 불변식(코드에서 확인된 것)

| # | 불변식 | 근거 |
|---|---|---|
| 1 | **세션 하나 = 워커 스레드 하나 = 순차 처리** — 명령은 큐 순서대로 하나씩 돈다 · 세션 객체는 워커 스레드 안에서만 산다 | `worker.rs:1`~`2` · `worker.rs:1134` · [52 §2](52-session-modes.md) |
| 2 | **한 세션 = 한 번에 한 작업** — 호스트 판정 `Sess::blocked()` = `busy` 또는 `aux > 0` | `sessions.rs:360`~`362` · [52 §3](52-session-modes.md) |
| 3 | DB 작업 명령은 증표 `GatePass`가 있어야 보낸다(`submit`) · 통제 명령은 증표 없이(`control`) — 서로 바꿔 부르면 `debug_assert`가 잡는다 | `sessions.rs:391`~`400` · `sessions.rs:407` |
| 4 | 증표를 만드는 길은 둘뿐 = `Sess::pass`(막히지 않았을 때) · `Sess::pass_queued`(이유를 적는 예외 · 접속 넷) — 사용처 수는 시험이 4로 고정 | `sessions.rs:380`~`388` · 시험 `no_host_code_bypasses_the_gate`(`sessions.rs:2169` · `2209`~`2212`) |
| 5 | 호스트 코드는 워커 큐에 직접 넣지 못한다 — `worker.dispatch(`는 `sessions.rs`의 두 곳만 | 같은 시험(`sessions.rs:2185`~`2205`) |
| 6 | `busy`는 **완료 신호**로만 풀린다 · `aux`는 각 보조 요청의 답으로 줄어든다 | `events.rs:1345`~`1355` · `sessions.rs:373`~`376` · 필드 주석 `sessions.rs:62`~`65` |
| 7 | 실행 앞에 끼워 보낸 재접속의 완료 신호는 `skip_done`만큼 넘긴다(뒤따르는 실행이 아직 돈다) | `sessions.rs:101`~`102` · `events.rs:1348`~`1355` · 올리는 곳 `session.rs:981` |
| 8 | **패닉 격리** — 명령 하나의 패닉은 `catch_unwind`로 잡고, 세션을 버린 뒤 `RunEvent::Error` → `RunEvent::Disconnected` → `ConnOutcome::Disconnected` → 완료 신호 `Some` 순으로 낸다(UI가 `busy`에 갇히지 않게) | `worker.rs:1136` · `worker.rs:2350`~`2369` |
| 9 | 완료 신호를 보내는 명령 = `Connect` · `ConnectSpec` · `Disconnect` · `Run` · `Explain` · `Commit` · `Rollback`(일찍 돌아가는 갈래 포함) | `worker.rs:1147` · `1262` · `1283` · `1329` · `2046` · `2084` · `2121` · `2167` · `2184` · `2196` · `2312` |
| 10 | 완료 신호를 **보내지 않는** 명령 = 보조 요청(답 하나가 끝 = `Keys` · `Rebuilt` · `Applied` · `ImportDone` · `ExportDone` · `Page` · `Count`) · `CloseCursor` · `SetUnit` · `KillSession` · 변수/모드 통제 명령 · `Quit` | `worker.rs:1337`~`1986`에 `dtx.send` 없음(grep) · `worker.rs:2050`~`2054` |
| 11 | 워커는 되묻는 동안 그 명령 안에서 **막힌 채 기다린다** — 비밀번호(`pw_rx.recv`) · 입력값(`input_rx.recv`) · 그동안 세션은 "바쁨" · 묻기 전에 앞선 물음의 늦은 답을 버린다 | `worker.rs:943`~`951` · `worker.rs:2189`~`2192` · `worker.rs:736` · `751` |
| 12 | 비밀번호 되묻기는 한 접속 시도에서 틀린 시도 `ASK_WRONG_MAX`(2)회까지 | `worker.rs:509` · `worker.rs:938`~`984` |
| 13 | 전체 조회의 끝 = `Page`(`all` = 참) — 증분 표시의 `Batch`들 뒤에 빈 `Page`가 닫는다 | `worker.rs:267`~`268` · `worker.rs:1706` |
| 14 | 취소는 큐를 타지 않는다 — 깃발(배치 경계에서 멈춤) + 드라이버 취소 핸들(별도 스레드 `nsql-cancel`) · 핸들은 실행 · 페치 직전에 그 작업의 것으로 맞춘다 | `worker.rs:792`~`815` · `worker.rs:1351` · `worker.rs:2206` |
| 15 | 문장 타임아웃 감시는 실행 세대가 그대로일 때만 취소한다(다음 실행을 잘못 끊지 않게) · 실행이 끝나면 세대를 올린다 | `worker.rs:2215`~`2227` · `worker.rs:2285` |
| 16 | 재계산이 켜진 실행은 `Vars`를 보류했다가 하나로 합쳐 한 번만 낸다(표 = 마지막 · `changed` = 합집합) | `worker.rs:651`~`682` · `worker.rs:2248`~`2257` · `worker.rs:2279`~`2282` |
| 17 | `Cmd::Run` 갈래는 끊김을 이미 알렸으면(`broken_told`) `Broken`을 다시 보내지 않는다 · 깃발을 내리는 자리(`ensure_alive` 안 · `Alive` 1회)는 주석으로만 확인(`worker.rs:1036`) | `worker.rs:1037` · `worker.rs:2298`~`2311` |
| 18 | 항목 안의 사건 순서 = `Begin` → (`Binds` 실행 직전) → 결과(`ResultSet` · `Done` · `Error`) → `Timing` | 변형 주석(`run/lib.rs:376` · `382`) — 러너의 내는 자리는 읽지 않았다(§7) |
| 19 | `ConnectionClosed` 바로 뒤에는 그 접속 실패의 `Error`가 온다 · 호스트는 `Disconnected`와 달리 세션을 거두지 않는다 | `run/lib.rs:275`~`277` · `events.rs:1081`~`1082` |
| 20 | 채널 넷(`RunEvent` · `ConnOutcome` · 완료 신호 · `TestResult`) **사이의 순서는 보장되지 않는다** — 받는 쪽은 §3의 고정 순서로 훑을 뿐이다(완료 신호를 맨 뒤에 읽어, 같은 수거에 함께 온 사건이 먼저 반영된다) | `events.rs:231`~`267` · `1076`~`1079` · `1345` |

## 6. 버전 규약

### 6-1. 지금 상태 — 전부 프로세스 안(in-process) 형

| 메시지 | 경계 | 근거 |
|---|---|---|
| `Cmd` · `ConnOutcome` · `FetchStop` · `InputReply` · `PwReply` · `TestResult` | **크레이트 안** — `pub(crate)` · 같은 바이너리의 스레드 사이 채널로만 이동 | `worker.rs:30` · `182` · `713` · `737` · `753` · `2388` |
| `Req` · `Resp` | **파일 안** — 비공개 열거형 | `explorer.rs:313` · `644` |
| `RunEvent` · `TestReport` | **크레이트 사이**(`pub`) — `nsql-run`이 정의하고 `nexa-sql` · `nsql-cli`가 쓴다 · 같은 작업공간에서 함께 빌드 | `run/lib.rs:253` · `629` · `worker.rs:22` · `crates/nsql-cli/src/main.rs:36` |
| 버전 필드 | 위 형 어디에도 **없다** | 정의 전부(§2) |
| 직렬화 | 위 형은 직렬화되지 않는다 — `Arc<AtomicBool>` · `Secret` · `Arc<BTreeMap>` · `PathBuf` 같은 프로세스 안 값을 그대로 싣는다 | `worker.rs:101` · `754` · `121` · `74` |

경계를 **넘는** 것은 이 메시지들이 아니라 그 아래의 드라이버 호출이다: 워커 → `Runner` → `Box<dyn Session>` → (확장 드라이버면) `nsql-abi`의 C 함수표 + 바이너리 코덱(`abi/lib.rs:1`~`5`). 코덱이 싣는 것 = 접속 스펙 · 요청 · 결과 집합 · 실행 결과 · `DbError` · `Caps` · 벌크 옵션 · 카탈로그 행(코덱 함수 이름 `spec` · `request` · `result_set` · `result` · `db_error` · `caps` · `bulk_opts` · `catalog_table` · `catalog_column` — `abi/lib.rs:281` 이하). 따라서 `RunEvent::ResultSet.rs` · `Error.error` · `Timing.timeline` 같은 **실린 값**은 확장 드라이버에서 코덱을 거쳐 온 것일 수 있지만, 메시지 봉투 자체는 본체 안에서만 만들어진다.

### 6-2. `nsql-abi`의 규약(정렬 기준 · D-347 · D-350)

| 규칙 | 내용 | 근거 |
|---|---|---|
| 버전 상수 | `ABI_VERSION: u32 = 2` — "함수표 배치나 코덱이 호환되지 않게 바뀌면 올린다(본체는 다른 버전을 거부)" | `abi/lib.rs:21`~`22` |
| 적재 검사 | 정확히 일치해야 적재 — `vt.abi_version != ABI_VERSION`이면 거부 | `crates/nsql-driver-dyn/src/lib.rs:184`~`190` |
| 올리지 않는 방침 | 올리면 설치된 확장이 전부 거부된다 → 호환되는 덧붙임은 버전을 그대로 두고 한다 | `abi/lib.rs:439` |
| op 번호 | `ops` 모듈 = 1~19 · "ABI 고정 · 추가만 한다" · 새 op는 함수표 배치를 바꾸지 않는다 | `abi/lib.rs:174`~`216` · `abi/lib.rs:14` |
| 모르는 op | 드라이버가 `STATUS_DB_ERROR` "unsupported op"로 답하고 본체는 그 기능을 없는 것으로 다룬다 | `abi/lib.rs:14`~`15` · `abi/lib.rs:1486` |
| 꼬리 필드 | 결과 코덱 끝에 덧붙임 — 옛 드라이버는 리더 `at_end`로 빈 값 · 옛 앱은 꼬리를 읽지 않음 | `abi/lib.rs:435`~`439` |
| 기능 비트 | `ops::CODEC_FEATURES`(19)가 꼬리 필드 사용 여부를 비트로 알림 · 새 비트는 꼬리 필드를 더할 때 함께 | `abi/lib.rs:212`~`223` |
| 순서 고정 표 | `Stage` ↔ u8 = "새 단계는 끝에만 더한다 · 모르는 코드는 디코더가 건너뛴다" | `abi/lib.rs:225` |
| 스레드 규칙 | 세션 호출은 한 번에 하나(본체가 직렬화) · `cancel`만 다른 스레드에서 | `abi/lib.rs:9`~`10` |
| 결정 원장 | D-347 = ABI v1(함수 13 · 다른 버전 거부) · D-350 A단계 = v2(+ `call` · 콜백 둘) | [10](10-decision-record.md) 473행 · 476행 |

### 6-3. 정렬 — 지금 코드가 지키는 것과 제안

| # | 규칙 | 지위 | 근거 · 이유 |
|---|---|---|---|
| 1 | 메시지 봉투(`Cmd` · `ConnOutcome` · `RunEvent` …)는 프로세스 안 형이다 — 버전 필드를 두지 않고, 변형을 더하면 컴파일러가 받는 쪽의 빠진 갈래를 잡는다(워커의 `match cmd`에는 받아 넘기는 `_` 갈래가 없다) | 지금 코드 | `worker.rs:1136`~`2347`(전 변형 나열 · `Quit`이 마지막 갈래) |
| 2 | 스레드 규칙은 ABI와 **같은 모양**이다 — ABI "세션 호출은 한 번에 하나 · 취소만 다른 스레드" = 워커 "세션당 순차 · 취소는 `nsql-cancel` 스레드" | 지금 코드 | `abi/lib.rs:9`~`10` · `worker.rs:1134` · `worker.rs:806` |
| 3 | 패닉 규칙도 같은 모양이다 — ABI "패닉이 경계를 넘지 않는다(`STATUS_PANIC`)" = 워커 "명령 하나의 패닉이 워커를 죽이지 않는다" | 지금 코드 | `abi/lib.rs:7`~`8` · `worker.rs:1135`~`1136` |
| 4 | DB 작업 변형을 `Cmd`에 더하면 `is_control`에 넣지 않는다(기본 = 증표 필요) · 통제 변형이면 `is_control` 목록에 한 줄 | 지금 코드 | `worker.rs:161`~`177` · `sessions.rs:392` · `398` |
| 5 | 새 `Cmd` 변형은 **끝 신호를 하나 정한다** — 완료 신호(`busy`를 올린 실행 갈래) 또는 답 변형 하나(`aux`를 올린 보조 요청) 또는 "없음"(호스트가 `busy` · `aux`를 올리지 않는 명령) | **제안**(지금 코드는 셋 중 하나를 따르지만 규칙으로 적힌 곳은 없다) | §5의 9 · 10 |
| 6 | 답 변형은 요청을 가리는 열쇠(`key` · 이름)를 그대로 싣는다 | **제안**(지금 `key`를 싣는 것 = `Applied` · `Import*` · `Export*` · `Page` · `Requery` · `FetchProgress` · `Batch` · `Count` · `Keys`는 테이블 표기 · `Rebuilt`는 열쇠 없음) | `worker.rs:202`~`279` |
| 7 | 진행 변형은 보내는 쪽이 간격을 둔다(상한 없는 큐라 받는 쪽이 막을 수 없다) | **제안**(지금 = 적재 · 내보내기 200 ms · 전체 조회는 배치마다) | `worker.rs:219` · `230` · `261` |
| 8 | `RunEvent`는 공개 형이므로 변형 · 필드를 바꾸면 GUI(`events.rs`) · CLI(`crates/nsql-cli/src/main.rs:1546`) · 로그 매핑 `log_entries_at`(`run/lib.rs:398`)을 함께 고친다 | **제안**(세 곳이 받는다는 것은 사실 · "함께 고친다"는 절차는 적힌 곳 없음) | 같은 줄 |
| 9 | 이 메시지들을 프로세스 밖으로 내보내게 되면(예: 22 §0의 RPC 프로세스 호스트) 그때 ABI 규약을 그대로 따른다 — 버전 상수 하나 · 번호는 추가만 · 모르는 번호 = "지원 안 함" 오류 · 필드는 꼬리에 덧붙임 + 기능 비트 | **제안**(지금은 내보내는 곳이 없다) | §6-2 |
| 10 | `ConnOutcome`의 갈래(접속 · 보조 답 · 진행 · 생존)를 이름이나 형으로 가르는 일 | **제안 아님 · 관찰**만 — 머리 주석("접속 계열 명령의 결과")과 실제 쓰임이 벌어져 있다(§7) | `worker.rs:180` · §2-2 |

## 7. 알려진 빈 곳 · 미확인

| # | 항목 | 상태 |
|---|---|---|
| 1 | `TestResult`의 진행 틱은 보낼 때 `wake`를 부르지 않는다(`worker.rs:2422`~`2426`) — UI가 다른 사건으로 깨어날 때까지 틱이 큐에 머무는지, 다른 틱(접속 창의 타이머 등)이 수거를 돌리는지 | 미확인 |
| 2 | 러너가 `Begin` · `Binds` · 결과 · `Timing`을 내는 실제 순서(§5의 18)는 변형 주석에서만 읽었다 — `nsql-run`의 내는 자리 대조 안 함 | 미확인 |
| 3 | `Cmd::ConnectSpec` 갈래 본문(`worker.rs:1150`~`1255`)과 `Count` · `Keys` · `Rebuild` · `Apply` · `Import` · `ExportStream` 갈래 본문은 보내는 줄만 확인했다 — 실패 갈래마다 답이 반드시 하나 오는지 전수 대조 안 함 | 미확인 |
| 4 | 탐색기 `Req` · `Resp`의 변형별 값 · 세대(`gen`) 필드 유무 · 요청 큐의 상한/합치기 · `meta_thread` 루프 · 탐색기가 여럿일 때(`explorers.rs`)의 채널 소유 | 미확인(이름 · 줄 · 채널 생성만 확인) |
| 5 | 코덱을 "RPC 프로세스 전송에도 재사용"한다는 서술(`abi/lib.rs:5`)의 구현 유무 | 미확인(주석만 읽음) |
| 6 | D-347 행의 꼬리는 "op 17"이라고 적는다([10](10-decision-record.md) · 10-23 A단계 때의 값) · 지금 코드의 op는 1~19다(`abi/lib.rs:177`~`215` · 18 `CANCEL_DROPS_SESSION` · 19 `CODEC_FEATURES`) — 원장은 결정 당시 기록이라 고치지 않는다 · 지금 값은 코드가 원천 | 기록 시점 차이(사실) |
| 7 | `ConnOutcome` 머리 주석은 "접속 계열 명령의 결과"인데 20개 가운데 접속 · 생존 갈래는 8개(`Connected` · `ConnectFailed` · `DriverInstall` · `Disconnected` · `PasswordNeeded` · `SessionId` · `Broken` · `Alive`)이고 나머지 12개는 보조 요청의 답 · 진행이다 | 이름과 쓰임의 벌어짐(사실) |
| 8 | 채널마다 큐 길이를 재는 계측 · 상한 설정 키는 찾지 못했다(큐는 전부 `mpsc::channel` = 상한 없음) — 39 §3 부하원 원장에 이 큐들이 어떻게 올라 있는지 대조 안 함 | 미확인 |
| 9 | 범위 밖으로 둔 채널(AI · `probe` · 드라이버 관리자 · 파일 · 프로젝트 · 검색 등 `mpsc::channel` 사용처 다수)은 이 문서에 없다 | 범위 밖 |
