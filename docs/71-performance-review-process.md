# 71 · 성능 종합 점검 프로세스 — 규정 대상 · 순서 · 판정 (사용자 09-22)

> **요청**(사용자 09-22): *"성능 평가해달라는 요청에 대해서 규정된 대상, 순서에 따라 종합 점검이 진행되도록 점검 프로세스 정리."* + 앞선 같은 지시의 점검 차원 열거 — *"메모리 · 실행 속도 · 동적 라이브러리 개수 · 정적 라이브러리 개수 및 최종 용량 · 구성 파일 개수 · 메모리 회수 · 로딩된 상태에 대한 데이터 구조 및 재사용성 · 파일 및 메모리 사용량 최적화 · 속도 · 실행 · 기능 · 용량 · I/O 속도 · 병목 · 프로세스 & 쓰레드 적용 · 기능이 메인 프로세스에 영향을 미치는지."*
>
> **이 문서의 자리**: [26 성능 아키텍처](26-performance-architecture.md)는 *원칙과 실측 기록*, [39 자원 거버넌스](39-resource-governance.md)는 *부하원 원장과 설정*, [65 OS별 비교](65-cross-os-performance-comparison.md)는 *3-OS 대조*다. 이 문서는 그 셋을 **언제 · 어떤 순서로 · 무엇을 보고 판정하는가**로 묶은 **절차서**다. "성능 점검해줘"라는 한 마디가 오면 여기 §2의 순서를 그대로 돈다.
>
> ★ **12-03 · 정규 흐름 = `scripts/perf.sh`**(사용자 12-03 "정규화된 검증 방법을 통해 지속적으로" · D-577 · [129](129-performance-size-build-roadmap.md)) — 아래 A~G의 측정을 한 명령으로 돌리고 기준선과 대조한다. 대응 = A 크기 → `size` 단계 · B 기동 → `startup` · C 메모리 · C-2 회수 → `memory`(정점 · 안정 · 닫은 뒤 · trim) · D 시나리오 → `scenario` · E 누수 → `mem.leak.*` · F 벤치 → (perf.sh 밖 · 기존 bench) · G CLI → `cli` · 빌드 시간 → `build`(full). 수치 원장 = 129 · 이 문서 = 절차 · 판정 원리.

---

## 0. 원칙 다섯 줄

1. **측정 먼저 · Release로 · 같은 시각 A/B**. 빌드 직후 첫 실행은 버린다([61 §4](61-core-design-and-working-rules.md)).
2. **격리 설정 폴더**(`NSQL_HOME`) + **기동 명령**(`NSQL_STARTUP_CMD`)으로만 몬다 — 키·마우스 주입 없음, 사용자 설정 폴더 불변([61 §2-4](61-core-design-and-working-rules.md)).
3. **절대값이 아니라 ① 같은 기기의 전/후 ② 예산([26 §5](26-performance-architecture.md) · [39 §2](39-resource-governance.md)) ③ 형상**(셀당 바이트 · 피크/상주 비율 · 회수 여부)을 본다.
4. **차원을 빠뜨리지 않는다** — §1의 12개는 매번 답이 있어야 한다(해당 없음도 답이다).
5. **점검은 원장을 갱신하며 끝난다** — 새 부하원은 [39 §3](39-resource-governance.md)에, 수치는 [26 §7](26-performance-architecture.md)·[65](65-cross-os-performance-comparison.md)에, 남은 것은 [TODO](TODO.md)에.

---

## 1. 규정 대상 — 12 차원(원장)

| # | 차원 | 무엇을 재나(지표) | 단계 | 원장·기준 |
|---|---|---|---|---|
| D1 | **최종 용량** | GUI/CLI 실행 파일 바이트 · PE/ELF 섹션별(`.text`/`.rdata`) · 드라이버 feature별 증분 | A | [64 §3-1](64-dbms-clients-and-driver-packaging.md) · 예산 30 MB(DR-17) |
| D2 | **정적 라이브러리 개수** | 링크되는 crate 수(워크스페이스/형제/외부 구분) | A | DR-3 예외 원장([10](10-decision-record.md)) — 외부 crate가 늘면 근거를 적는다 |
| D3 | **동적 라이브러리 개수** | 기동 때 무조건 올리는 import DLL/so · 지연 import · 런타임 `LoadLibrary`/`dlopen` · 실제 로드된 모듈 | A | 기동 시간의 원천 · Oracle OCI만 런타임 로드([64](64-dbms-clients-and-driver-packaging.md)) |
| D4 | **구성 파일 개수** | `NSQL_HOME` 아래 실제로 생기는 파일·폴더와 크기 · 언제 생기나 | A | [21](21-connection-profiles.md) · [33](33-distribution-and-packaging.md) — exe 옆에 쓰지 않는다(DR-27) |
| D5 | **기동 속도** | 창이 보이기까지 ms · 안정까지 CPU ms · `[startup]` 구간 | B | 예산 300 ms([39 §2](39-resource-governance.md)) |
| D6 | **메모리(상주·피크)** | 시나리오별 Private(win) / RssAnon·RSS(linux) / footprint(mac) · 피크 워킹셋 | C | [26 §7](26-performance-architecture.md) · 힙(창 버퍼 제외) ≤ 6 MB |
| D7 | **메모리 회수** | 탭·결과를 놓은 뒤 기준선 복귀 여부 · `memtrim` 전/후 | C·E | [59 §2](59-large-file-handling.md) |
| D8 | **반복 누수** | 같은 동작 N주기의 **뒤 절반 기울기**(MB/주기) | E | 0에 수렴해야 한다(힙 조각은 예외로 설명) |
| D9 | **실행·입력 속도** | 글자 입력 ms · 평상시 그리기 ms · 되돌리기 ms · 문장 준비 µs · 프레임 ms | F | 프레임 ≤ 8 ms · 입력 ≤ 16 ms |
| D10 | **I/O 속도** | 파일 열기(첫 페인트까지) · 적재 CPU · UI가 멎는 시간 · 프로젝트 스캔 · 설정 읽기 | B·G | UI 정지 0([61 §2](61-core-design-and-working-rules.md) 불변식) |
| D11 | **프로세스 · 스레드** | 이름 있는 스레드 원장(언제 생기고 언제 죽나) · 자식 프로세스 · 상주 스레드 수 | C·G | [39 §3](39-resource-governance.md) 등재 = 끄는 키 |
| D12 | **메인 프로세스 영향** | 그 기능이 UI 스레드를 잡는가 · 창 전체를 막는가 · 그 탭에만 갇히는가 | G | "오래 걸리는 일은 그 대상(탭) 하나에 가둔다"([61 §2](61-core-design-and-working-rules.md)) |

> **D13(횡단) 향상 모드**: 위 전부를 `perf.boost` off/on으로 한 번 더 본다(단계 D) — 자세히 [45](45-perf-boost-benchmark.md).
> **D14(횡단) 데이터 구조·재사용성**: 적재된 상태를 무엇이 몇 벌 들고 있나 · 복사인가 공유인가 · 세대(rev) 열쇠가 있나 — 수치가 아니라 **구조 심사**이고 [39 §3-7](39-resource-governance.md)의 프로파일 표에 적는다.

---

## 2. 순서 — A부터 G까지

```
A 인벤토리 ─→ B 기동 ─→ C 시나리오 상주 ─→ D 향상 모드 A/B ─→ E 누수 주기
   (용량·의존·구성)      (기동 CPU)        (메모리·스레드)      (같은 시나리오 off/on)   (기울기)
                                   └─────→ F 벤치(입력·그리기·되돌리기·엔진)
                                   └─────→ G 병목 추적(프레임·strace·[startup]·I/O)
```

**왜 이 순서인가**

1. **A가 먼저다** — 용량·의존·구성 파일은 앱을 띄우지 않고 재고, 여기서 늘어난 것이 보이면 뒤 단계의 해석이 달라진다(예: crate가 늘었다 → 기동·용량 회귀의 1차 용의자).
2. **B는 C보다 앞** — 기동 경로의 회귀는 모든 시나리오의 바닥을 올린다.
3. **C 다음에 D** — 향상 모드는 *같은 시나리오의 차이*로만 의미가 있으므로 기준(off)이 먼저 있어야 한다.
4. **E는 C 뒤** — 기준선을 모른 채 주기를 돌리면 "오르는 중"인지 "원래 그 값"인지 못 가른다.
5. **F·G는 C·D와 독립** — 앱이 아니라 벤치·트레이스로 재므로 언제든 끼워 넣을 수 있다. 다만 **회귀가 보이면 G로 내려가 원인을 지목**하고 끝낸다(숫자만 남기고 끝내지 않는다).

**생략 규칙**: 문서·주석만 바뀐 변경은 A만. UI 배치만 바뀌면 A·C. 자료 구조·적재 경로·스레드·설정 기본값을 건드렸으면 **전 단계**.

---

## 3. 단계별 방법 · 도구 · 판정

실행기: **Windows `scripts/win-perf-all.ps1`** · **Linux `scripts/linux-perf-all.sh`** · macOS는 단계별 도구를 손으로(§7).

```powershell
pwsh -NoProfile -File scripts/win-perf-all.ps1 -HomeDir C:\tmp\nsql-home -DataDir C:\tmp\nsql-data -Out target\perf-win
pwsh -NoProfile -File scripts/win-perf-all.ps1 -HomeDir ... -DataDir ... -Out ... -Stages boost   # 한 단계만
```

### A. 인벤토리 — `scripts/win-inventory.ps1`

| 재는 것 | 방법 | 판정 |
|---|---|---|
| D1 용량·섹션 | PE 헤더 직접 파싱(의존 0 · `dumpbin` 불필요) | 예산 30 MB · 전 커밋 대비 +5 % 이상이면 근거를 적는다 |
| D2 crate 수 | `cargo tree -p <bin> --edges normal` 중복 제거 | 외부 crate가 늘면 DR-3 예외 원장에 등재됐는가 |
| D3 동적 | PE import(1번) + delay import(13번) 디렉터리 · 기동 뒤 `Process.Modules` | import가 늘면 기동 경로를 다시 본다 · delay는 0이 정상(지연 로드를 쓰지 않는다) |
| D4 구성 파일 | 격리 홈으로 한 번 기동·종료한 뒤 재귀 열거 | 새 파일이 생겼으면 [33](33-distribution-and-packaging.md)·[21](21-connection-profiles.md)에 적혔는가 · 지울 수 있는가 |
| 설정 키 | `nsql config list all` · `list perf` | 새 부하원에 끄는 키가 있는가([39 §3](39-resource-governance.md)) |

### B. 기동 — `scripts/win-startup-probe.ps1` · `NSQL_TRACE_FRAMES=1`의 `[startup]`

창 핸들까지 ms · `-SettleSecs`까지 CPU ms · 그때의 Private/핸들/스레드를 `-Runs`번 재고 **중앙값**. 구간이 필요하면 `[startup]` 누적 로그로 어느 단계가 늘었는지 지목한다(Linux 91차의 글꼴·아이콘 병목을 이렇게 찾았다 — [26 §7-7](26-performance-architecture.md)).

- **맥 = `scripts/mac-startup.sh`**(T-464 · 11-01) — 기준 열 = **app-win**(`[startup:resumed] window N` · ms since main = 창 표시)과 **paint**(`first paint at +N`) · 바깥 "window"(첫 stderr 줄까지 · spawn 포함)는 **참고치** · 바깥 시계는 perl `Time::HiRes`(python3 금지 — 기동 160~250 ms/회가 값에 더해져 양봉을 만든다 · 26 §7-19 각주) · 감지 루프 안에서 시계를 부르지 않는다.

### C. 시나리오 상주 — `win-perf-all.ps1 -Stages scenarios`(내부적으로 `win-big-probe.ps1`과 같은 표본)

**규정 시나리오**(늘리기만 하고 빼지 않는다 — 시계열 비교가 목적):

| # | 시나리오 | 기동 명령 | 무엇을 보나 |
|---|---|---|---|
| 1 | 기동(로그인 + 메인) | — | 바닥값 |
| 2 | 접속(SQLite) | 인자 `Local` | 워커·탐색기 스레드 |
| 3 | 보조 창 4(로그·트랜잭션·세션·설정) | `view.log,view.txlog,view.sessions,edit.prefs` | 창당 프레임버퍼 · GDI/USER |
| 4 | 2 MB 스크립트 | `open:<파일>` | 편집기 캐시 · 유휴 CPU |
| 5 | 결과 10만 행 × 5열 | `open:<질의>,@after:2000:run.all` | 셀당 바이트(≈ 61 B) |
| 6 | **프로젝트 패널**(09-22 신설) | `project.load:<파일>,@after:1500:view.project` | 트리 노드 · 지연 열거 |
| 7 | 확장 패널 | `view.extensions` | 네트워크 스레드가 잠드는가 |
| 8 | **탐색기 검색 인덱스 + 메타 3층 워머**(09-26 신설 · 84 · 85 · 실서버 Oracle) | 인자 = 접속 문자열 · `@after:22000:explorer.stat:<f>,mem.dump:<f>` | L1 이름 인덱스·L2 컬럼/코멘트 워머가 끝난 뒤 상주(`Meta`/`MetaCols`/`MetaDetail` 계측) · 백그라운드 세션 CPU · A/B = `explorer.search_index off` + `meta.warm_comments off` + `meta.warm_columns_max 0`(s9b) |
| 9 | **탐색기 검색 진행**(84 §4 애니메이션 · 판정 스레드) | `@after:5000:explorer.filter:1171` | 검색 중 프레임 최대·평균(애니메이션이 매 프레임인가) · 완료 뒤 유휴 CPU 복귀 |
| 10 | **객체 상세 패널**(86) | `view.object_details,explorer.expand:1,explorer.expand:2,explorer.select3,explorer.select4,details.dump:<f>` | 선택마다 왕복 0(메타·캐시) · 패널 상주 · 프레임 |
| 11 | **SQL Preview 모달**(83 §4) | `explorer.menu:3,explorer.pick:gen:ddl,sqlprev.dump:<f>` | 모달 창 표면 · DDL 생성 왕복 · 닫힌 뒤 회수 |
| 12 | **L3 회수**(85 §4 · TTL) | `meta.detail_ttl_secs=15`·`cols_ttl_secs=15` → `mem.dump` 18 s / 58 s | `MetaDetail`·`MetaCols` 바이트가 TTL 뒤 줄어드는가(회수 = 유휴 틱) |
| E+ | 누수 주기 2종(09-26) | `explorer.filter:1171;explorer.filter:` ×8 · `view.object_details;view.object_details` ×10 | 검색 결과·부분 폴더·상세 패널 상자가 주기마다 남는가 |
| 13 | **메모리 창**(10-07 신설 · 80 §4 · Windows `8.memwin`) | `open:<10만 행>,@after:2000:run.all,@after:6000:view.memory` | 창이 열린 동안 1초 표본(`mem.refresh_ms` · 부품 순회 + `QueryWorkingSet` 전용 WS 집계 + 그리기)의 유휴 CPU·상주 — 2·5번 대비 증분 · 닫힌 뒤 = L5로 |
| 14 | **프로젝트 패널 + 폴더 감시**(10-07 신설 · T-293 · `9.projwatch`) | `project.load:<파일>,@after:1500:view.project`(`project.watch` 기본 켬) | 6번(09-22 · 감시 전)과 차이 = 감시 스레드 1 + 핸들 · 사건 없을 때 CPU 0인가 |
| E+ | **L5 메모리 창 열고 닫기**(10-07) | `view.memory;view.memory` ×10 | 표본 이력(60칸)·창 표면이 닫을 때 비워지는가(80 §5 "닫힌 뒤 상주 0") |

맥 실행기 `scripts/mac-perf-all.sh`는 8~12·E+를 **`NSQL_PERF_ORACLE_TARGET`(접속 문자열·프로필)이 있을 때만** 돈다(실서버 읽기 접속 · 61 §2-4 한 줄 고지). 계측 덤프 기동 명령 = `explorer.stat:<파일>` · `mem.dump:<파일>`(메모리 창 표본 = 총량·anon·부품 원장 12칸 · 09-26) · `details.dump:<파일>` · `sqlprev.dump:<파일>`.

각 시나리오에서 Private·WS·피크·핸들·GDI·USER·스레드·유휴 CPU(6초)를 찍는다.

**기능 전수(V3 · 102 §5-7)와 짝**: `scripts/win-func-check.ps1` S01~S96(10-10 **S96** = 폴더 변경 감시 플래시 `Folder change applied` · mac ok · Linux = TTL 폴백 생존만 · **S95** = 큰 결과 썸 드래그 i32 넘침 회귀 · `grid.vdrag:3000` · mac·Linux = `linux-func-check.sh` 같은 S95 · 10-07 S80~S94 신설 = 메모리 창 · 플래시/폴더 감시/향상 모드 · 삭제 탭·디스크 보기 · Plain Text 폴백 · 확장 뷰 탭 표식 · 탭 툴팁 · 색인 재열거 · T-305 기동 명령 창 셋 · T-285 승격) + E2E 넷(`conn-cmd` · `mac-grid-edit` · `mac-bulk` · **`win-vars-e2e.sh`**(10-07 신설 · 변수 Scope/층/CLEAR/자동 타입/글로벌 파일 · SQLite 메모리 DB)). 시나리오 **설계·갱신 = 개발 세션 · 수행·기록 = 협업 세션**(사용자 10-07).

**기능별 E2E(10-10 · 실서버는 `-P <실제 설정 폴더>` = 프로필을 격리 홈으로 복사 · 읽기만 · 키 주입 0)**:

| 스크립트 | 무엇 | 실행 | 10-10 mac |
|---|---|---|---|
| `scripts/define-e2e.sh` | `&` 치환 방언 기본(D-272) — ① CLI plan 4방언 ② 실서버 CLI run ③ GUI 입력 창 덤프(`input.dump`) + 결과 값 | `scripts/define-e2e.sh -o <출력> -P "$HOME/Library/Application Support/nexa-sql" -d oracle:APPDB,mssql:PLANDB,postgres:Repository,sqlite:Demo` | 47/0 |
| `scripts/linux-fetch-consistency-e2e.sh` | 페치 일관성(10-11 · 사용자 "Count보다 더 많이") — `SELECT ROWID AS RID, A.*` 전체 조회 A/B(■→재질의→⇊)/C(ORDER BY ROWID) · `grid.col`로 RID 전열 덤프 · 판정 = 행 수 = COUNT(*) · `uniq -d` 0 · more=false · 10-12 B = 재질의 **확인 토스트**(`toast.dump` → 버튼 동작 `grid.refetch:` 존재 → `toast.action`) 판정 +1 · 실서버 읽기만 | `scripts/linux-fetch-consistency-e2e.sh -o <출력> -P <실제 설정 폴더> -t <표> [-O A,B,C]` | 9/0(Linux 10-11) · **10/0**(10-12 · 토스트 판정 포함) |
| `scripts/linux-scroll-e2e.sh` | 그리드 스크롤(10-12 · 썸 드래그 잔존·가로 휠) — Local sqlite 자동 · 1차 실행 썸 좌표 → 2차 ① 가로 휠 ② 썸 끌기 ③ 푸터 놓음 ④ 조건 줄 놓음 ⑤ 반대 휠 + 패닉(`grid.thumbs` · `ui.hwheel` · `ui.down/up`) | `scripts/linux-scroll-e2e.sh -o <출력>`(2코어 VM = clippy와 동시 실행 금지 · 1차 7 s 대기) | 8/0(Linux 10-12) |
| `scripts/mac-trim-e2e.sh` | macOS IOSurface 유휴 해제(`gfx.mac_present_trim_ms`) — `mem.dump` `Surfaces=` 4시점 + 메모리 창 캡처 · 비교군 trim=0 | `scripts/mac-trim-e2e.sh -o <출력>` | 3/0(유휴 69.8 → 28.2 MB · 끔 69.8 유지) |
| `scripts/pkg-overload-e2e.sh` | Oracle 패키지 오버로드 멤버 `#n` · Arguments 분리 · 멤버/패키지 Call · `net.changed` 로그 | `scripts/pkg-overload-e2e.sh -o <출력> -P <실제 설정 폴더> [-p APPDB -s APPDB_SB -k PKG_STAT_GATHER_BSY -m PRC_RUN_ALL]` | 14/0 |

### C-2. 메모리 **회수** 시험(D7) — 규정 대상(사용자 09-22 "편집기·결과 그리드·대용량·다중 결과 그리드·커서 회수 시험이 없었다")

E(누수 주기)는 *되풀이의 기울기*를 보고, 여기는 **놓은 뒤 기준선으로 돌아오는가**를 본다. 각 항목은 ① 기준선(기동+접속 Private) ② 올림(대상을 만든 뒤 Private) ③ 놓음(닫기·비움 뒤 즉시) ④ `memtrim` 뒤(59 §2-1 · 유휴 회수 주기 지나서) 네 점을 찍고, **④ − ① ≤ 허용치**면 통과. 기동 명령은 C의 것과 같은 규약(`@after:`).

| # | 대상 | 올림 | 놓음 | 무엇이 남으면 안 되나 | 허용치 |
|---|---|---|---|---|---|
| R1 | **편집기 탭**(2 MB · 70만 줄) | `open:<2MB>` | 탭 닫기(`file.close_tab`) | `TextBuf`·줄 캐시·되돌리기 기록·구문 캐시(59 §6 · 60) | +2 MB |
| R2 | **결과 그리드**(10만 행 × 5열) | `open:<질의>,@after:2000:run.all` | 결과 탭 닫기 / 새 질의로 덮음 | `ResultData` Arc 세그먼트·`View`·텍스트 캐시(DR-33 · 43 §6) — 참조 하나라도 남으면 세그먼트 전체가 남는다 | +3 MB |
| R3 | **대용량 파일**(65 MB · L1/L2) | `open:<65MB>`(적재 완료 대기) | 탭 닫기 · 적재 중 Esc 취소 둘 다 | 자리 탭·`PreparedText`·적재 스레드 버퍼(59 §5) · 취소 경로의 반쪽 결과 | +8 MB |
| R4 | **다중 결과 그리드**(결과 탭 8개 · 각 1만 행) | 질의 8개 순차 실행(43 결과 다중 탭) | 탭 하나씩 닫기 → 전부 닫기 | 탭별 `ResultData` · 고정 탭이 아닌 것의 자동 퇴거(43 §7) · 탭 목록 메뉴의 참조 | +3 MB |
| R5 | **커서 결과**(Oracle/PG refcursor 출력 뒤 · T-150) | `examples/oracle-refcursor-pkg.sql` 실행 → 커서 결과 탭 | 결과 탭 닫기 · 접속 해제 | 클라이언트에 남은 **페치 대기 커서**(RowSource · 아직 안 읽은 서버 커서 핸들) · 접속 해제 뒤 워커의 커서 소유 | +1 MB · 서버 열린 커서 0(`v$open_cursor`/`pg_cursors`) |
| R6 | 결과 + 편집기 동시(R1+R2 반복 5회) | 위 둘을 번갈아 | 전부 닫기 | 서로의 캐시가 상대를 붙드는가(텍스트 캐시 예산 43 §6) | +4 MB |

판정 뒤 26 §7에 "회수 표"로 남긴다(전/후 4점 · 기기 · 판). **아직 실행하지 않았다**(사용자 09-22 "절차에 반영만 · 테스트는 나중에").

### D. 향상 모드 A/B — `-Stages boost`

**같은 시나리오 7개를 `perf.boost` off → on 순으로 번갈아** 돌리고 차이를 낸다. 끝나면 반드시 `off`로 되돌린다(스크립트가 한다). 판정: 향상 모드는 **동작 결과를 바꾸지 않으면서** 유휴 CPU·스레드·핸들·상주를 줄여야 한다. 결과·행 수·타임아웃이 달라지면 강제 표에 잘못 들어간 키가 있다는 뜻이다([39 §4-6](39-resource-governance.md) 제외 목록).

### E. 누수 주기 — `scripts/win-leak-cycle.ps1`

같은 동작 묶음을 N번 되풀이하고 **뒤 절반의 기울기**(MB/주기)를 본다. 규정 주기: 큰 파일 열기/닫기 · 10만 행 재실행 · 보조 창 여닫기 · 프로젝트 패널 여닫기 · 새 탭/닫기. 첫 1~2주기의 상승은 캐시가 차는 정상이다.

### F. 벤치 — nexa-ui `bench_editor` / `bench_undo` · nsql-run `bench_vars`

앱을 띄우지 않고 재는 순수 비용. 70만 줄·4만 줄의 입력/그리기, 되돌리기(낱말·붙여넣기), 문장 준비(µs). **자료 구조를 바꿨으면 단순 모델과의 난수 대조 테스트**를 같이 돌린다([61 §2](61-core-design-and-working-rules.md)).

### G. 병목 추적(회귀가 보일 때만)

| 증상 | 먼저 볼 것 | 도구 |
|---|---|---|
| 유휴 CPU가 높다 | 어느 창·어느 구간이 매 프레임 다시 그리나 | `NSQL_TRACE_FRAMES=1`의 `[frames]` 구간별 ms |
| 기동이 느리다 | 어느 초기화가 늘었나 | `[startup]` 누적 · Linux는 `strace -f -ttt` |
| 입력이 느리다 | 경로인가 그리기인가 표시인가 | `tmark` 입력→present 한 줄(`win-latency-probe.ps1`) |
| 파일 열기가 느리다 | 사본이 몇 벌인가 · 첫 페인트가 무엇을 재나 | `[load]` · 피크/상주 비율 |
| 메모리가 안 준다 | 누가 들고 있나 | 소유 구조 감사 + `memtrim` 전/후([59 §2-1](59-large-file-handling.md)) |

---

## 4. 판정 기준

> ★ **12-03 · 판정 규칙 보강(129 §3-3)** — 시간 = 가장 빠른 실행(`*_min_ms`)으로 판정 · 중앙값 info · 눈금 `env.calib_cpu_us`가 기준선 ±10 % 밖이면 시간 판정 NOISY · 창 크기 고정(1400×900) · 메모리 = footprint 안정값(settled · trimmed) · 허용 편차 기본 = 크기 2 % · 메모리 10 % · 빌드 25 % · 시간 15 %(첫 기준선 `perf/baseline-macos.tsv` = 12-03 1회 · 3회 측정 뒤 지표별 조정 · 누수 기울기는 ±200 %).

| 지표 | 기준 | 출처 |
|---|---|---|
| 기동(창까지) | ≤ 300 ms | [39 §2](39-resource-governance.md) |
| 프레임 | ≤ 8 ms(120 fps 여유) · 드래그 중에도 | [39 §2](39-resource-governance.md) |
| 입력(글자 하나, 큰 파일) | ≤ 16 ms | [59](59-large-file-handling.md) |
| 유휴 CPU | 0에 가깝게(창 4개 포함 6초에 ≤ 100 ms) | [26 §7-3](26-performance-architecture.md) |
| 유휴 상주(창 버퍼 제외 힙) | ≤ 6 MB | [26 §7-2](26-performance-architecture.md) |
| 결과셋 | 셀당 ≈ 61 B · 10만 행 < 150 MB | DR-17 |
| 누수 기울기 | ≈ 0(설명 가능한 힙 조각만) | [26 §7-5](26-performance-architecture.md) |
| 실행 파일 | ≤ 30 MB | DR-17 |
| UI 정지 | 0(오래 걸리는 일은 그 탭에 갇힌다) | [61 §2](61-core-design-and-working-rules.md) |

**회귀 판정**: 같은 시각 A/B에서 ① 상주 +5 % 또는 +1 MB ② 유휴 CPU 2배 ③ 기동 +20 % ④ 벤치 항목 +20 % 중 하나라도 넘으면 **원인을 지목할 때까지 단계 G**로 내려간다. 넘지 않아도 "왜 늘었는지 설명할 수 있는가"가 진짜 기준이다.

---

## 5. 기능을 추가할 때 — 등재 체크리스트

새 기능을 넣은 커밋은 아래를 채운 뒤에야 "끝"이다(§1의 12차원을 기능 하나에 적용한 것).

1. **부하원인가?** 스레드·소켓·디스크·매 프레임 재그리기·캐시를 쓰면 [39 §3](39-resource-governance.md)에 등재하고 **끄거나 상한을 두는 설정 키**를 만든다(사용자 09-16 규칙).
2. **향상 모드 판정** — 동작 결과에 영향이 0이면 [39 §4-6](39-resource-governance.md)의 `BOOST` 표 후보, 결과가 바뀌면 **개별 스위치로만**(09-21 결정).
3. **스레드·프로세스** — 이름을 주고(`Builder::new().name(...)`) 언제 죽는지 적는다. 상주라면 왜 상주인지.
4. **메인 프로세스 영향** — UI 스레드에서 몇 ms를 쓰나 · 오래 걸리면 그 탭에 가두는가.
5. **데이터 구조·재사용** — 적재된 상태를 몇 벌 들고 있나 · 복사 대신 공유(`Arc`·세그먼트·인덱스 뷰 — DR-33)인가 · 세대 열쇠로 캐시를 무효화하나.
6. **구성 파일** — 새 파일을 만들면 이름·위치·크기 상한·수명(언제 지우나)을 [33](33-distribution-and-packaging.md)에.
7. **용량·의존** — 외부 crate를 더했으면 DR-3 예외 원장에.
8. **[39 §3-7 기능 성능 프로파일](39-resource-governance.md)에 한 줄** — 위 항목을 압축한 원장 행.
9. **네트워크를 만들면** [26 §8](26-performance-architecture.md) 6항목 점검.
10. **측정** — 해당 시나리오가 없으면 §3 C의 규정 시나리오에 추가한다(늘리기만 한다).

---

## 6. 산출물 · 기록 위치

> ★ 12-03 · perf.sh 산출 = `target/perf/<시각>/summary.txt`(첫 줄 REGRESS · BETTER · PASS · NOISY · NOBASE · MISSING) + `metrics.tsv` + 원 로그 · 이력 `target/perf/history.tsv` · 기준선 `perf/baseline-<os>.tsv`(저장소 · 갱신 = 사용자 확인 뒤) · 요약 수치 = [129](129-performance-size-build-roadmap.md).

| 무엇 | 어디에 |
|---|---|
| 원자료(수치 · stderr) | `target/perf-<os>-<날짜>/`(저장소에 넣지 않는다) |
| 시나리오 표 · 해석 | [26 §7](26-performance-architecture.md)에 날짜·차수로 새 절 |
| 3-OS 대조 | [65](65-cross-os-performance-comparison.md) |
| 향상 모드 | [45](45-perf-boost-benchmark.md) |
| 새 부하원 · 기능 프로파일 | [39 §3](39-resource-governance.md) |
| 발견·조치·남은 것 | `docs/journal/<날짜>.md` → [DEVLOG](DEVLOG.md) → [STATUS](STATUS.md) → [TODO](TODO.md) |

---

## 7. OS별 도구 대응

| 단계 | Windows | macOS | Linux |
|---|---|---|---|
| A 인벤토리 | `win-inventory.ps1`(PE 파싱) | `otool -L` · `size` · `du` | `ldd` · `readelf -d` · `size` |
| B 기동 | `win-startup-probe.ps1` | `/usr/bin/time -l` + `[startup]` | `linux-startup.sh` · `strace -f -ttt` |
| C 시나리오 | `win-perf-all.ps1 -Stages scenarios` · `win-big-probe.ps1` | `ps -o rss,%cpu` · `NSQL_TRACE_MEM`(`phys_footprint`) · `vmmap` | `linux-probe.sh`(`/proc/<pid>/status` RssAnon) |
| D 향상 모드 | `-Stages boost` · `bench-boost.ps1` | (미구현 — 손으로) | (미구현 — 손으로) |
| E 누수 | `win-leak-cycle.ps1` | (미구현) | `linux-leak.sh` |
| F 벤치 | `cargo run --release -p nexa-ctl --example bench_editor` | 같음 | 같음 |
| G 병목 | `NSQL_TRACE_FRAMES` · `win-latency-probe.ps1` | `sample` · `NSQL_TRACE_FRAMES` | `strace` · `NSQL_TRACE_FRAMES` |

지표가 OS마다 다르다는 점을 잊지 않는다: Windows **Private Bytes**(창 프레임버퍼 포함) ↔ macOS **`phys_footprint`**(레티나 버퍼 2~3벌 포함) ↔ Linux **RssAnon**(창 버퍼는 공유 매핑이라 제외) — 절대값 비교가 아니라 형상 비교다([65 §3](65-cross-os-performance-comparison.md)).

---


**macOS(09-24 · 100차)**: `scripts/mac-perf-all.sh`(B 기동 `mac-startup.sh` · C 시나리오 `mac-probe.sh` · D 향상 모드 = 같은 실행기의 s8 · E 누수 `mac-leak.sh` · CLI 타이밍) · A 인벤토리 = `otool -L`·`stat`·`cargo tree`·`config list all`(스크립트 없이 한 줄) · F 벤치 공통 · 메모리 지표 = `vmmap --summary`의 Physical footprint(≈ Windows Private) + RSS · 결과 = 26 §7-11.

> 실행 기록 = 각 날짜 journal · 아래 §8~§12 = 이력(11-01 정합)

## 8. 이번 실행(2026-09-22 · Windows 93차 뒤 · 94차)

**전 단계 A~F를 돌렸다**(G는 회귀가 없어 들어가지 않았다). 결과 = [26 §7-8](26-performance-architecture.md)(A 인벤토리 · B 기동 · C 시나리오 · E 누수 · F 벤치) · [45 §4](45-perf-boost-benchmark.md)(D 향상 모드) · [39 §3-7](39-resource-governance.md)(기능 프로파일 · 스레드 원장).

| 단계 | 한 줄 결과 |
|---|---|
| A 인벤토리 | GUI 10.07 MiB · crate 165(외부 142) · **동적 import 27 = 전부 OS 제공 · 지연 0** · 구성 파일 3개 294 B · 설정 키 343(부하원 25 · 강제 36) |
| B 기동 | 창까지 **47 ms**(89차 141) · 3초 CPU 156 ms(500) — Linux에서 고친 아이콘·글꼴 캐시가 3-OS 공통이라 Windows에 그대로 들어왔다 |
| C 시나리오 | 기동 11.10 · 접속 9.82 · 2 MB 21.14(89차 27.45) · 10만 행 39.43 · **프로젝트 패널 = 접속 +0.07 MB · CPU 0** · 확장 패널 10.20 |
| D 향상 모드 | 유휴 CPU가 어느 상태에서도 0 · 2 MB 스크립트 −26 % · 확장 패널 CPU −86 % · **결과 데이터는 불변**(설계 확인) |
| E 누수 | 파일 0.008 · 10만 행 0.136(89차 0.26~0.30) · 로그 창 0.000 · **프로젝트 패널 0.000** MB/주기 |
| F 벤치 | 70만 줄 입력 3.4/4.1 ms · 4만 줄 전 기능 8.8 ms · 되돌리기 0.08 ms · 문장 준비 1.3 µs — 전부 이전과 같다 · **70만 줄 전 기능 84 ms는 새 데이터**(앱은 그 크기에서 L2로 기능을 끈다) |

**이번에 새로 재지 않은 차원**(정직하게 남긴다): **D7 회수 시험 C-2(R1~R6)** — 이번 실행 때는 목록 자체가 없었다(사용자 09-22 지적 뒤 신설 · 실행은 다음 점검) · **D10 I/O 속도** — 파일 열기의 첫 페인트·적재 CPU·UI 정지 시간은 [59 §5-3·§6-2](59-large-file-handling.md)의 84차 실측(65 MB 여는 CPU 0.33초 · UI 정지 0 · 첫 페인트 0.15~0.2초)을 그대로 쓴다. 이번 F 단계의 70만 줄 `set_text` 58 ms · 첫 페인트 100 ms가 그 근사치이고 같은 자릿수다. 적재 경로를 건드리는 변경이 오면 C·G에서 `[load]`와 함께 다시 잰다. **G 병목 추적**은 회귀가 없어 들어가지 않았다.

**측정 도구에서 나온 교훈 둘**(둘 다 고쳤다): ① PowerShell은 변수 이름의 대소문자를 구분하지 않아 `$stages = $Stages.Split(...)`가 `[string]` 파라미터로 되돌아가 **모든 단계가 조용히 건너뛰어졌다**(결과 파일이 비어야 알아챘다) ② 앞 시나리오가 큰 결과를 들고 있으면 종료에 수 초가 걸리는데 400 ms만 기다려 다음 표본이 "이미 죽은 프로세스"의 0을 냈다. → **0은 값이 아니라 측정 실패다**: 실행기는 죽은 표본을 1회 다시 재고(`Sample-Retry`), 종료를 `WaitForExit`로 기다린다. 09-19의 "계측이 지연을 만들지 않게"와 같은 종류의 함정이다.

이 문서가 생기기 전까지 점검은 매번 "그때 필요한 것"만 골라 돌았다(09-14 메모리 · 09-17 향상 모드 · 09-19 큰 파일 · 09-21 종합 · 09-22 Linux 전수). 앞으로는 §2의 순서가 기본값이고, 생략할 때 **왜 생략했는지**를 보고에 적는다.

## 9. 두 번째 실행(2026-09-22 · 95차 · 사용자 "누락 없이 · 정확하게 · 충분한 시간")

전 단계 A~F(5회·8초) + **C-2 R1~R6 첫 실행**(`scripts/win-mem-reclaim.ps1`) — 결과 = [26 §7-9](26-performance-architecture.md) · 회귀 0 · 회수 6항목 허용치 안. 기능 점검 자동화(`scripts/win-func-check.ps1` · journal 09-22 §62)는 성능 측정과 **순차**로(앱 인스턴스가 겹치면 유휴 CPU가 오염된다).

C-2 실행기가 배운 것 → §C-2 절차에 반영: ① `grid.max_rows`를 올리지 않으면 10만 행이 200행으로 잘려 회수 시험이 헛돈다 ② 65 MB는 `file.large_ask_mb`(기본 50) 때문에 열기 선택 팔레트가 떠 기동 명령으로는 못 고른다 → 격리 설정 0 ③ 결과 탭 닫기는 `ui.click`으로 × 자리(활성 탭이 첫 자리일 때 같은 좌표) ④ memtrim 유휴 주기는 `mem.trim_secs`로 앞당긴다(기본 300초) ⑤ R5는 실서버 — 스크립트 밖.

**이번에도 새로 재지 않은 차원**: D10 I/O 속도(84차 실측 유지) · G 병목(회귀가 없어 안 들어감 · 70만 줄 첫 페인트만 단독 재측정으로 판정).

## 10. 세 번째 실행(2026-09-23 · 96차 · 사용자 "모든 변경 정리 뒤 전체 성능 점검 다시 · 개선 확인 · 필요하면 수정 · 전체 테스트 자동화")

전 단계 A~F(5회·8초) → **회귀 1건 발견 → 수정 → C·D·E 재측정 → E 연장 시험(L2 30주기)** → 기능 점검 자동화 전수(`win-func-check.ps1` S01~S51) 순으로 돌았다. 결과 = [26 §7-10](26-performance-architecture.md).

이번 실행이 프로세스에 더한 것:
- **G 단계의 실제 사용례**: 시나리오 표에서 한 행만 튀면(프로젝트 패널 +2 MB · 핸들 +82) **D 단계의 강제 키 목록이 곧 원인 후보표**다 — 향상 모드 on 열이 이전 값으로 돌아오면 그 시나리오에서 강제되는 키(`project.icons`) 하나가 원인. 그다음 구성 요소를 나눠(워커/COM · OS 이미지 리스트 · 앱 캐시) 각각 "앱이 줄일 수 있는가"를 판정하고, 줄일 수 없는 몫은 [39 §3](39-resource-governance.md) 원장에 **수치와 함께** 등재한다.
- **E 단계 판정 보강**: 뒤 절반 기울기가 0.05~0.2 MB/주기로 회차마다 흔들리는 항목(L2)은 10주기로 결론 내지 말고 **30주기 연장**(`win-leak-cycle.ps1 -Cycles 30 -ArgList "Local"` — 프로필 인자를 빼면 접속 없이 도니 표본이 9.5 MB에 머문다)으로 평탄화 여부를 본다 · 상한이 있는 구조(카드 스택 `run.toast_max` · `log.max_lines` · `txlog.max_entries`)는 먼저 후보에서 뺀다.
- **E 단계 판정 보강 2(121차 · 10-12)**: 30주기 기울기가 0.1 안팎으로 단조이고 기동 명령 `mem.dump` 원장 5묶음(결과·편집기·메타데이터·UI·런타임)이 평탄한데 other만 늘면 **60주기로 상한 도달 여부를 본다** — `mem.trim`으로 안 내려와도 할당자 커밋 여유일 수 있다(121차 L2 = 30주기 0.117 · trim 뒤 그대로 → 60주기 49주기 뒤 평탄 · 상한 ≈ 기준 +6 MB · [26 §7-17](26-performance-architecture.md)). 앱 묶음이 주기 따라 늘면 그때는 보유 결함 → 그 묶음을 코드로 추적.
- **A 단계 설정 키 집계 규칙 확정**(T-168 ①): `nsql config list all`은 HIDDEN을 뺀 수(레지스트리 `key:` 405 − HIDDEN 9 ≈ 395) — 회차 비교는 같은 규칙이므로 그대로 쓴다.
- 성능 측정 → 기능 점검(캡처)의 **순차 실행** 규칙을 다시 확인(둘 다 `target/` 아래 앱 인스턴스를 강제 종료하므로 겹치면 서로를 죽인다).

## 11. 네 번째 실행(2026-09-26 · Mac 100차 후반 · 사용자 "추가된 기능을 포함해 성능·속도·용량·메모리·회수 실측 전수 · 테스트 문서 보완")

- 순서 A → B → C(1~7 + **신규 8~12**) → D → E(+ 누수 2종) → F → G 전부 · 실행기 `scripts/mac-perf-all.sh`(신규 시나리오 = `NSQL_PERF_ORACLE_TARGET` 게이트 · 행 번호 `NSQL_PERF_ROW_TABLES`) + 보충 `perf-rerun.sh`/`perf-tail.sh`(세션 스크래치) · 계측 덤프 기동 명령 `mem.dump:<파일>` 신설.
- 결과·해석 = [26 §7-12](26-performance-architecture.md). **회귀 없음**(늘어난 것 전부 지목: IOSurface +40 MB · 신규 기능 +2 MB · 워머 진행 중 CPU) · 좋아진 것 = 기동 −31~36 % · 10만 행 정지 1,726 → 33 ms · 활성 유휴 CPU 170~200 → 40~50.
- G에서 나온 일 = **T-224 상향**(캐럿 부분 present) · **T-227**(객체 상세 응답 → `MetaStore::set_detail` · L3 원장/회수 대상) · **T-228**(CLI 200행 wall +50 ms 기동 구간 지목).
- 절차 보완 = §3 C 규정 시나리오 8~12·E+ 등재 · 맥 A/B 표준 6종(`mem.statusbar` · `editor.caret_blink` · `ui.animations` · `gfx.mac_present` · `explorer.search_index` · 향상 모드) · **회수 시험은 워머를 끄고 잰다**(`meta.warm_columns_max 0` · `meta.warm_comments off` — 워머가 채우는 동안은 TTL 회수를 판정할 수 없다 · s13 교훈) · 새 계측 대상은 반드시 `memstat::Cat` 원장에(패널 로컬 캐시는 보이지 않는다).

## 12. 다섯 번째 실행(2026-10-23 · Windows 137차 · 사용자 "메모리·속도·용량·체감 속도 등 전반 회귀 시험")

- 순서 A → B → C(1~9) → D → E(L1~L5) → C-2(R1~R6 · R5 제외) → F → G · 실행기 `win-perf-all.ps1` + `win-mem-reclaim.ps1` · Release **full** · 결과 = [26 §7-18](26-performance-architecture.md) · **회귀 없음** · R3b 65 MB 적재 중 취소 OVER = **시험 시점 문제**(적재가 ≈100 ms로 빨라져 150 ms 뒤 취소가 열린 탭에 닿음 · 취소 @6020/6080 ✓ · 실행기 6150 → 6060 · 264c5a1 · T-407) · 설명된 증가 = 기동 화면 +2.0 MB(T-397 로그인 창) · 실행 파일 +4.29 MiB(드라이버).
- 협업 세션 운영 = 측정 단계 직전에 개발 세션에 **"측정 시작"** → 개발은 컴파일·빌드 정지 → 끝나면 **"측정 끝"**(수치 오염 방지 · 이번 실행에서 처음 적용 · 측정 직전 개발 Debug 빌드 1건은 끝날 때까지 25초 대기).
- 절차 보완(이번 교훈): ① **워밍업 기동은 실행기가 시험 자료·프로필을 만든 뒤에** — 빈 격리 홈에서 앱을 먼저 띄우면 빈 `profiles/`가 생겨 실행기의 `Local` 프로필 생성(폴더 없을 때만)이 건너뛰어지고 접속 시나리오가 접속 없이 돈다(1차 B~E 무효) → 실행기 쪽 판정을 `profiles` 폴더가 아니라 `nsql conn list`의 `Local` 존재로 — ✅ **반영됨(10-26 139차 win · T-408 · `^Local\s` · R3b TRaise 6040)** ② 적재가 빨라지면 R3b(열고 150 ms 뒤 취소)의 시점이 적재 구간과 어긋난다(10-23 실제 = 65 MB ≈100 ms · OS 캐시) → 취소 시점은 적재 시작 직후(현재 60 ms)로 두고, 시점 근거를 40 ms 표본으로 함께 남긴다 · `-TRaise`는 취소 **전** 시각이어야 "올림"이 맞다(T-408).

## 13. 상시 점검 항목(옛 번호 §8 중복 → §13 · 11-01 정합) — 완성 팝업 반응(사용자 09-24 "인텔리센스 속도는 매우 마음에 들어 · 이 상태가 유지되도록 지속 검토")

- 기준: 팝업 ↑/↓·마우스 이동 1프레임 ≤ **15 ms(Debug · 의존 최적화)** / ≤ 10 ms(Release) · 행마다 서버 질의 0(카드는 머문 대상만) · 같은 행 안 MouseMove = 다시 그리기 0.
- 방법: 격리 인스턴스 `NSQL_HOME=<격리> NSQL_NO_ACTIVATE=1 NSQL_TRACE_FRAMES=1 NSQL_STARTUP_CMD='@after:1500:view.memory' target/debug/nexa-sql`(메모리 창 250 ms 갱신 = 입력 없이 4 fps) → `[frames] n=60 avg … present …` 줄 · 기준선 = 26 §7-12(Debug 13.9 · Release 9.8 ms).
- 언제: 완성(`intel*`·`intel_card`·`ctxmenu`)·그리기·present 경로를 바꾼 커밋마다 · 기본값(`gfx.mac_present` · 프로필)을 건드리면 반드시.
