# 39 · 자원 거버넌스 — 기준(표준) · 거버너(설정 체계) · 상시 점검(게이트) (사용자 요청 09-16)

> **요구**(사용자 09-16 원문 요약): ① *"DB나 네트워크 성능, GPU나 CPU를 사용해서 성능을 저하시킬 수 있는 기능, UI 등은 모두 설정으로 제한시킬 수 있는 큰 설계"* ② *"이미지 아이콘, 네트워크 과도한 시도, DB 요청이나 결과 페치, 업무 처리 과정의 메모리 누수 등 광범위한 목표를 설계하고 지속적으로 점검하면서 최종 제품이 이를 준수하는 기준이 필요"*.
> **결론 한 줄**: 자원을 쓰는 기능은 **전부 "부하원(load source)"으로 등재**되고(§3 원장), 등재된 부하원은 **예외 없이 설정 키 하나 이상으로 끄거나 상한을 둘 수 있으며**(§4 거버너), 각 도메인은 **수치 기준**(§2 표준)을 갖고 **자동 점검**(§6 게이트)이 릴리스마다 그 준수를 증명한다. 세 조각은 [30 아키텍처 패턴](30-architecture-patterns.md)의 "포트 + 레지스트리 + 설정 선택"을 그대로 따른다.
> **상위 원장**: [26 §8 네트워크 부하](26-performance-architecture.md)는 이 문서 §3의 NET 열로 흡수된다(표는 그대로 두고 이 문서가 상위). [37](37-file-picker-performance.md)의 실측 절차는 §6의 도구가 된다.

---

## 0. 원칙 — 여섯 줄

1. **등재 없는 부하 없음.** 스레드를 만들거나, 소켓을 열거나, 디스크를 읽거나, 매 프레임 다시 그리거나, 캐시를 키우는 코드는 §3 원장에 한 줄 있어야 한다. 원장에 없으면 리뷰에서 막는다(30 §1-2 체크리스트 7번).
2. **모든 부하원은 설정으로 끄거나 상한을 둘 수 있다.** 키는 `nsql-settings::REGISTRY`에만(자주 안 바꾸면 `HIDDEN`) · 값은 즉시 반영(재시작 0) · `nsql config list perf`로 한 번에 본다.
3. **기본값 = 지금 동작 그대로.** 이 설계는 동작을 바꾸지 않는다. 바꾸는 것은 "제한할 수 있는 자리"를 만드는 일이다. 절전·원격 세션 자동 감지는 **안내만**(자동 전환은 D-58).
4. **수치 기준은 측정 가능해야 한다.** "빠르게"가 아니라 "유휴 사설 메모리 ≤ 12 MB · 5주기 뒤 핸들 증가 0 · 프로브 분당 ≤ N". 못 재는 기준은 기준이 아니다.
5. **점검은 사람 손을 타지 않는다.** 단위 테스트(회귀) · `#[ignore]` 계측 테스트(수치) · 스크립트(실기 자동화) · CI 게이트(3-OS) 4층. 사람은 결과 표만 본다.
6. **부하는 사용자 행동에 비례한다.** 사용자가 아무것도 안 하면 앱은 (열려 있는 접속 창의 신호등 말고는) 네트워크·CPU를 0에 가깝게 쓴다. 실행·조회는 사용자가 시작했을 때만.

---

## 1. 경쟁 제품 — 무엇을 어떻게 제한하나

| 제품 | 마스터 스위치 | 개별 상한 | 우리가 가져올 것 |
|---|---|---|---|
| IntelliJ | **Power Save Mode**(인스펙션·인덱싱·완성 끔 · 상태줄 아이콘) | `idea.max.intellisense.filesize` · 파일 크기별 강조 끔 | 한 번에 끄는 모드 + 상태줄 표시 + "왜 꺼졌는지" 안내 |
| VS Code | 없음(개별만) | `workbench.reduceMotion`(auto = OS) · `editor.largeFileOptimizations` · `files.watcherExclude` · `editor.maxTokenizationLineLength` · `search.followSymlinks` | OS reduce-motion 존중 · 큰 파일 최적화 · 토큰화 상한 |
| DBeaver | 없음 | `resultset.maxrows`(200) · `fetch size` · `Read metadata on connect` · `Keep-alive` · `Connect timeout` · 메타데이터 캐시 | 페치 상한·크기 · 접속 시 메타 읽기 끔 · keep-alive 주기 |
| Sublime | 없음 | `index_files` · `gpu_window` · `animation_enabled` · `hot_exit` | 인덱싱 끔 · 애니메이션 끔 |
| Chrome / OS | 절전 모드(배터리 20% 이하 자동) · macOS "동작 줄이기" · Windows "애니메이션 표시" | 프레임 상한 · 배경 탭 스로틀 | 배터리·원격 세션·접근성 신호를 **읽어서 안내** |

공통 결론: **개별 상한(수십 개) 위에 모드 하나**. 우리는 여기에 **원장(전수표)과 게이트(자동 점검)**를 더한다 — 경쟁 제품 어디에도 "이 제품이 만드는 부하의 전체 목록"은 없다.

---

## 2. 기준(표준) — 도메인별 수치 · 최종 제품이 지켜야 하는 것

> ★ **12-03 · 기준을 재는 길 = `scripts/perf.sh`**(129 §3 · D-577) — S-1(유휴) ↔ `mem.{login,conn}.idle_foot_mb` · S-14(기동) ↔ `start.{login,conn}.{appwin,paint}_min_ms` · `start.login.over_floor_ms`(D-580) · 10만 행 ↔ `mem.rows100k.settled_mb` · 바이너리 ↔ `size.gui_bytes` · 기준선 `perf/baseline-<os>.tsv` · mac S-14 300 ms 재정의(창 생성 바닥 측정 T-546 뒤) = **사용자 결정 대기** · Linux unwind GUI 31.99 MB(11-28) > DR-17 30 MB = 같은 HEAD 재측 대기(129 §4-1).

도메인은 여섯: **DB · NET · CPU · GFX(화면) · UI(반응) · MEM**. GPU는 우리 앱이 직접 쓰지 않는다(CPU 래스터 + softbuffer) — GPU 부하는 곧 **"다시 그리는 횟수 × 영역"**이므로 GFX 도메인으로 다룬다.

| # | 도메인 | 기준 | 측정 | 지금(09-16 실측) |
|---|---|---|---|---|
| S-1 | MEM | 유휴 사설 메모리 ≤ **12 MB**(창 1 · 접속 0) · 접속 1 ≤ 16 MB | `scripts/memcycle.ps1` 시작 행 · 26 §7 | 8.4 MB ✅ |
| S-2 | MEM | **반복 작업 누수 0**: 같은 작업 N주기(≥ 5) 뒤 사설 메모리 증가 ≤ 100 KB · 핸들·GDI·USER·스레드 증가 0(일회성 초기화는 1주기 뒤 제외) | `memcycle.ps1`(대화상자) · §6-2 시나리오 표(접속/해제 · 실행 · 탐색기 펼침 · 탭 열고 닫기 · 파일 열기/저장 · 설정 창) | 대화상자 ✅ · 나머지 미측정 |
| S-3 | MEM | 캐시는 전부 **상한이 있고 문서에 수치가 있다**(글리프 8192 · OS 아이콘 512 · 결과 행 `grid.max_rows` · 로그 줄 · 실행 취소 깊이) · 무한 성장 컨테이너 0 | 코드 리뷰 + `cargo test` 상한 테스트 | 글리프·아이콘 ✅ · 로그·undo 상한 미정(T-90d) |
| S-4 | NET | 사용자 행동 없이 나가는 패킷은 [26 §8](26-performance-architecture.md) 표의 경로뿐 · 신호등 = 접속 창 열림 + 시도한 프로필만 · 실패 = 지수 백오프(상한 32분) · 동시 ≤ `probe.max_inflight` · **자동 재접속은 사용자 실행 시 1회** | `nsql --trace-net`(T-90e: 소켓 열기마다 로그 1줄) · 로그 창 `net` 필터 | 규칙 ✅ · 추적 로그 없음 |
| S-5 | NET | 실패 서버에 대한 재시도 횟수 ≤ `probe.max_retries` · 접속 테스트·접속 동시 ≤ `connect.max_concurrent` · 초과는 FIFO | 단위 테스트(`ProbePolicy`) | ✅ |
| S-6 | DB | 결과 페치는 `grid.max_rows`(200)까지만 · 페치 왕복 1,000행 ≤ 2 · 메타 조회는 **펼친 노드만**(사전 프리페치 0) · 실행 중 폴링(Oracle 라이브 로그)은 실행 중에만 · 접속 시 추가 왕복 ≤ 2(SID · 방언 확인) | `Timeline` 단계(Fetch 왕복 수 = `--timing`) · 워커 테스트 | 200 ✅ · 왕복 수 계측 미노출 |
| S-7 | DB | 응답 없는 서버가 UI를 잡지 않는다: 실행·접속·해제·메타 조회 어느 것도 UI 스레드에서 블록 0 · Disconnect는 즉시(09-16 11차) · 문장 타임아웃 설정 가능(`db.statement_timeout` · T-90b) | 워커 교체 테스트 · 실기(VPN 끊기) | Disconnect ✅ · 타임아웃 ✅ 09-29 T-249(아래 표 · 11-01 정합) |
| S-8 | CPU | 유휴 CPU **0.0%**(애니메이션 없을 때 `WaitUntil` = 다음 깜빡임뿐) · 애니메이션 중 프레임 간격 ≥ 33 ms(≤ 30 fps) · 프레임 1회 ≤ 8 ms(26 §5) | `typeperf`/작업 관리자 60초 평균 · 37 §5 프레임 계측 | 유휴 0% ✅(WaitUntil) · 프레임 ✅ P-1~4 |
| S-9 | CPU | 큰 입력에 상한(★ 규칙 09-22: 원장의 키는 **읽는 코드 위치**를 함께 적는다 — 키만 만들고 안 읽던 `highlight_max_kb`·`max_occurrences` 재발 방지 · 크기 상한의 원장 = [72](72-size-limits-and-large-file-constraints.md)): 구문 강조는 큰 파일 단계 L2(`file.large_syntax_level` · [72](72-size-limits-and-large-file-constraints.md))에서 평문(`editor.highlight_max_kb`는 09-22 폐기 — 미배선이었다) · Ctrl+D/Alt+F3 다중 선택 ≤ `editor.max_occurrences`(09-22 배선) · 그리드 정렬은 상한 행 안에서만 · 파일 검색은 `search.threads`·`search.max_file_kb`·`search.max_matches`(36 · D-598) | 단위 테스트(상한 경계) | 미구현(T-90c) |
| S-10 | CPU/디스크 | UI 스레드는 디스크·네트워크를 만지지 않는다(nexa-ui 20 §2-2) · OS 아이콘·열거·프로브는 워커 · 워커는 **사용 뒤 회수**(대화상자 닫힘 = 스레드 0 · 유휴 30초) | `resource_tests`(nexa-fs) · 스레드 수(`memcycle`) | ✅ |
| S-11 | GFX | 다시 그리기는 **변경이 있을 때만**(입력·이벤트·애니메이션 목표 변경) · 마우스 이동만으로 전체 창 재그리기 금지(hover는 `IntentFade` 70 ms 의도 판정 뒤) · 툴팁·페이드·깜빡임 각각 끌 수 있다 · **드래그 중 프레임 ≤ 2 ms**(1116×759 · 09-16 실측 1.3 ms) | `NSQL_TRACE_FRAMES=1`(✅ 09-16 · 60프레임 평균/최대 · 구간별 · ✅ 09-19 `input→present` 한 줄 = 입력→key→route→editor→request_redraw→RedrawRequested→paint→present 지점별 ms · `scripts/win-latency-probe.ps1`) | 규칙 ✅ · 계측 ✅(라운드 사각형 SDF 수정 뒤 6→1.3 ms) |
| S-12 | GFX | 이미지·아이콘은 **크기별 사전 스케일 캐시**(매 프레임 리샘플 0) · 코드 도형은 마스크 1회 래스터 · OS 아이콘은 비동기 + 상한 512 | nexa-ui 테스트(글리프 캐시 재사용) | ✅ |
| S-13 | UI | 입력 → 화면 반영 ≤ 1 프레임 · 팝업/메뉴는 동기 · 긴 작업은 진행 표시("Loading…")와 **취소/해제 가능** | 실기 · S-7 | ✅ |
| S-14 | 전체 | 기동: **macOS = 그 기계의 빈 창 바닥 + 150 ms**(D-580 · 12-04 사용자 · 고정 300 ms 폐기 = 실제 창 빈 창 바닥 ≈293 ms와 같은 값이라 달성 불가였다 · 이 맥 ≈445 ms) · Windows · Linux ≤ 300 ms(바닥 미측정 · 종전 그대로) · 첫 창까지 네트워크 0 · 디스크 읽기 = 설정·프로필·폰트만 | macOS = `scripts/perf.sh --visible`의 `start.login.over_floor_ms` ≤ 150(앱 첫 페인트 min − `examples/bare_window` 첫 프레임 min · 요약 머리 줄 판정 · 헤드리스는 참고값) · 그 밖 `--timing` 기동 단계 | macOS 12-04 실제 창 +112~130 ms = OK(헤드리스 +139~157 참고 · [129 §1-1-a](129-performance-size-build-roadmap.md)) · Windows · Linux 바닥 미계측 |
| S-14b | 전체(참고 · Debug) | Linux 2코어 VM 실측(10-26 · `NSQL_TRACE_FRAMES`): **Release lite** prefs_win→act_bar 84 ms · toasts→app 66 ms · resumed 192 ms / **Debug** act_bar 1.19~1.35 s · app 1.20~1.50 s · resumed 2.4~3.1 s(10-24 판과 같음 = 회귀 아님) | 기능 점검 대기 산정 기준 | 기록 |

**준수의 정의**: 릴리스 후보는 §6 게이트를 전부 통과하고, 위 표의 "지금" 열이 "✅"이거나 **미달 항목이 TODO에 있어야** 한다. 새 기능은 이 표의 어느 행에 걸리는지 PR/journal에 적는다.

---

## 3. 부하원 원장 — 지금 코드의 전수표(등재 = 설정 키 = 모드별 값)

열 설명: **키** = 있는 것은 그대로, **(신설)** = T-90에서 추가. **모드**는 §4 `perf.mode` 프리셋 값(full / balanced / low). `—` = 모드가 건드리지 않음(개별 키만).

### 3-1. DB

| 부하원 | 지금 상한 | 키 | full | balanced | low | 근거 코드 |
|---|---|---|---|---|---|---|
| 결과 페치 행 수 | 200 | `grid.max_rows` | 200 | 200 | 100 | `Runner::with_max_rows` |
| ★ 객체 찾기 v2(113 §4 · 10-15) = 검색 중에만 **창 전용 스레드 서버마다 1 + (`findobj.workers`−1)** + 같은 수의 메타 세션(끝나면 전부 종료 · 상주 0) · 사용자 검색 1회당 서버마다 (DB 수(SQL Server `findobj.all_dbs`) × 스키마 수 × 2~5) 질의(이름·설명 1 · 컬럼 1 · 소스 종류 묶음 1~3 · Oracle `ALL_SOURCE` 전수 LIKE는 수 초 가능) · 자동 재시도 0 · 작업 경계 취소 | 동시 작업 = `findobj.workers` · 응답 행 = `findobj.max_hits`/작업 · 호출 시간 = `meta.call_timeout_secs` · 객체당 줄 = `findobj.lines_per_object` | `findobj.workers` | 2 | 2 | 1 | `findobj_engine.rs` · `nsql_catalog::find` |
| 객체 찾기 결과 메모리(10-16 62·63) = 창이 열려 있는 동안만(실측 1072 객체 ≈ 654 KB) · **닫으면 전부 해제** + 1 s 뒤 힙 정리 · 주기 정리 안전망 · 원장 `Cat::FindObj` · 메모리 창 상세 `mem.detail` | `findobj.max_hits`(상한) | — | — | — | `findobj_win.rs` `release_results` · `app/memory.rs` |
| 결과 점진 표시(배치마다 이어 붙임 · 행 수 0 = 실행 뒤 자동 전체 조회 · 10-09) | 배치 하나만 메모리에(러너가 모으지 않음) · 탭 예산 | `grid.fetch_display`(whole = 종전) · `grid.memory_budget_mb` | incremental | incremental | incremental | `Runner::fetch_all_with` · `Grid::append_live` |
| Oracle DBMS_OUTPUT 회수(실행마다 GET_LINES 1회 · 09-30 D-239) | 켬 | `output.serveroutput`(끄면 스크립트 `SET SERVEROUTPUT ON`일 때만) | 켬 | 켬 | 켬 | `Runner::connect` → `set_option("serveroutput")` |
| Output 탭 보관 줄(편집기 탭마다) | 5000 | `output.max_lines` | 5000 | 5000 | 5000 | `OutputView::trim` |
| 페치 배열 크기(왕복당 행) | 드라이버 기본 | `db.fetch_size`(신설 · HIDDEN) | 500 | 500 | 200 | 드라이버 어댑터 |
| 문장 타임아웃 | 없음(드라이버 무한) | `db.statement_timeout`(신설 · 초 · 0 = 없음 ·✅ 09-29 T-249 구현·재등록) | 0 | 0 | 60 | 워커 `Cmd::Run` · 드라이버 cancel 포트 |
| 접속 시 추가 왕복(Oracle SID) | 1 | `oracle.live.source`(none이면 생략) | — | — | none | 워커 `ConnectSpec` |
| 실행 중 라이브 로그 폴링(Oracle) | `oracle.live.interval_ms` · 실행 중만 · 틱당 문장 1(session/table/pipe) + `oracle.live.longops`면 1 더 · 진행 중이면 건너뜀(프로필당 1) | `oracle.live.interval_ms` · `oracle.live.source` · `oracle.live.longops`(11-04 신설 · 기본 끔) | 1000 | 2000 | 끔 | `live_tick` · `nsql_run::live` |
| CLI `nsql run --live` 두 번째 접속(Oracle · 11-04) | 로그인 1 + 위와 같은 폴링 | `--live` 플래그를 준 실행만 · 스크립트 끝 = 마지막 1회 뒤 닫음 | — | — | — | `nsql-cli cmd_run` |
| 탐색기 메타 세션(접속마다 세션 1) | 1 | `explorer.visible`(숨김 = 세션 안 엶 · 신설 규칙) | 켬 | 켬 | 숨김 | `Explorer::connect` |
| 탐색기 메타 세션 **서버당 1**(DR-34 · 52 §2-2 · 그 서버에 붙은 세션 ≥1이면 유지 · 0이면 접속만 닫고 트리 유지) | 서버 수 · 유휴 회수 | `session.idle_secs`(메타 세션 유휴 닫기 · 다음 요청 때 재개) · `explorer.visible` | — | — | — | `ExplorerSet::sync_refs` · `suspend_if_idle` |
| CLI 접속 전 빠른 판정(SYN 1 · 12-26 T-345) | 접속 시도당 1(사용자 명령 안) · 해석용 짧은 스레드 1 | `probe.timeout_ms`(상한 · 끄는 키 없음) | — | — | — | `nsql-cli precheck_reachable` |
| 동작 직전 생존 판정(SYN 1 · 53) | 마지막 성공 뒤 60s | `probe.stale_secs`(0 = 신호등 조건만) · `probe.timeout_ms` | — | — | — | `worker::ensure_alive` |
| 탐색기 메타 가드 SYN(T-313 ① · 10-08 · 107 §6) | 카탈로그 요청당 최대 1(직전 오류·드라이버 힌트·`probe.stale_secs` 뒤에만 · 정상 운용 0회) | `probe.stale_secs` · `probe.timeout_ms` · 호출 상한 HIDDEN `meta.call_timeout_secs`(0 = `explorer.timeout` 15 s · 전경 요청만 · 배경 스레드 제외) | — | — | — | — |
| OS 네트워크 변경 감시 `netwatch`(T-313 ⑤ · 10-09 Windows · 10-10 macOS · **10-11 Linux** T-321) | Windows iphlpapi(스레드 0 · OS 콜백) · macOS SystemConfiguration · **Linux rtnetlink**(`RTMGRP_LINK`·IFADDR·ROUTE · 전용 스레드 `nexa-netwatch` 1 · `poll` 대기 · 유휴 CPU 0) → 깃발 + 깨우기 · 1초 합치기 · 평소 비용 0(사건 없으면 아무것도 안 함) | `net.watch`(켬 · 다음 시작부터) · 끝점마다 다음 동작 전 SYN 1회까지 | — | — | — | — |
| 프로젝트 폴더 변경 감시 `dirwatch`(T-293 · 10-07 Windows · 10-10 macOS · **10-11 Linux** T-321) | 스레드 = 루트 수 + 1(코디네이터) · Windows `ReadDirectoryChangesW` · macOS FSEvents(latency 0.2 s) · **Linux inotify**(폴더마다 watch ≈ 1 KB · `IN_MODIFY` 제외 · `max_user_watches` 상한 `ENOSPC` = 그 루트 포기 → `RootGone` → TTL 폴백) · 유휴 CPU 0 · 네트워크 0 | `project.watch`(켬) · `project.watch_debounce_ms`(400) · low 프로필 끔 | — | — | — | nexa-fs `dirwatch` · `app/goto.rs` |
| ★ **Linux 시스템 테마 감시**(T-38 잔여 · 10-24 138차 · `theme.rs` Linux imp = dconf 폴더 `$XDG_CONFIG_HOME/dconf` 1개를 nexa-fs `dirwatch` 재사용 · GNOME은 db를 임시 파일 → rename = `IN_MOVED_TO` 1회 · 틱에서 `theme::poll_changed()` → 조회 캐시 무효화 · System 모드면 `apply_theme`) | 스레드 1 + inotify watch 1 · 사건 때만 `gsettings` 1회(4~5 ms) · 폴링 0 · 상주 자식 프로세스 0(`gsettings monitor` 안 씀) · dconf 폴더 없으면 감시 없음 | `ui.theme_watch`(Appearance · ADVANCED) | on | on | off 후보 | `theme.rs` `imp::set_watch` · 진단 `NSQL_TRACE_THEME=1` |
| 끊긴 끝점의 배경 워머 정지(T-313 ④ · 10-09) | 끊긴 동안 컬럼 선적재·코멘트·인덱스 요청 0 · 복귀 때 재개 | 자동(레지스트리 `broken_since`) · 끊김 토스트 억제 창 `net.notify_quiet_secs`(60) | — | — | — | — |
| TCP keepalive 빈 세그먼트(PG·MSSQL · 53) | 60s | `net.keepalive_secs`(0 = 끔) | — | — | — | 드라이버 `set_keepalive_secs` |
| 메모리 회수(힙 → OS · 보이지 않는 탭의 그리기 캐시 해제 · 59 §2) | 큰 것을 놓은 1초 뒤 1회 + 유휴 300s(수 ms · UI 스레드) | `mem.trim_on_release` · `mem.trim_secs`(0 = 끔) · `mem.release_results_on_disconnect` | 300 | 300 | 300 | `App::mem_tick` · `memtrim.rs` |
| 변수 표 보존 파일(`<설정 폴더>/vars/<경로 해시>.sql` · 실행이 그 탭의 변수를 바꿨을 때만 · 수백 바이트 · 63 V4) | 실행당 ≤ 1회 쓰기 · 파일 열 때 1회 읽기(≤ 4 MB) | `vars.persist`(off = 끔) · `vars.persist_days` | on | on | on | `varsfile.rs` |
| macOS 화면 내보내기 표면 풀(IOSurface ≤ 4장(10-17 · 213차 = 3 → 4) × 창 픽셀 × 4 B + 폭이 16px 배수가 아니면 중간 버퍼 1장 · 62 §2-1) | 창마다 ≤ 4벌(레티나 메인 창 ≈ 21 MB/장) · 유휴 해제 `gfx.mac_present_trim_ms` 1500 → 창마다 앞 장만(10-10 실측 3장 62.4 MB → 1장 20.8 MB · footprint −41 MB) · **12-09 T-549(939bf00d) = 모든 창에 적용**(종전 = 메인 창만 → 보조 창 풀이 닫힐 때까지 남음 · `present.rs` 등록부 `trim_idle_all` · `next_idle_deadline` · `surfaces_bytes` · 로그인 화면 footprint 65.9 → 51.0 MB · 메모리 창 "표면" = 전 창 합계) · **12-20(nexa-ui 57e9e44) = 중간 버퍼(staging · 창 폭이 행 정렬과 어긋날 때 1장 = 로그인 창 @2x ≈ 7.75 MB)도 유휴 해제 · `resize` 때 놓음**(종전 = 창이 닫힐 때까지 유지 · `surfaces_bytes`는 staging을 세지 않음 · 로그인 51.4 → 43.4 MB) | `gfx.mac_present`(`softbuffer` = 끔 = 기본) | softbuffer | softbuffer | softbuffer | `present.rs` · nexa-sys `layer_present` |
| 편집기 그리기 캐시(본문 UTF-8 사본 + 행당 28 B · 세대 열쇠) | 탭당 ≈ 파일 크기 + 1 MB/4만 줄 · 보이지 않는 탭은 회수 때 해제 | (회수 설정과 같음) | — | — | — | nexa-ctl `TextBox::release_caches` |
| 외부 파일 변경 감시 스레드 `file-watch`(58 · stat 서명 + 달라졌을 때만 읽기) | 활성 창의 보이는 탭 2s · 비활성 0 | `file.external_change`(off) · `file.external_check`(focus) · `file.external_poll_ms`(0 · 향상 모드 0) | 2000 | 2000 | 0 | `App::ext_tick` · `nexa_fs::watch` |
| IME 안내 조회(journal 09-22 §34 · 가린 칸에 포커스가 있는 동안 150 ms마다 `GetKeyboardLayout`+`WM_IME_CONTROL` 둘 · 아니면 0) | 포커스 동안만 · 새 타이머 없음(창 tick) | `input.ime_hint`(끄면 0 · 옛 `ui.ime_hint` = `RENAMED` · 11-01 정합) | on | on | off | `imehint.rs` · `conn_win`/`input_win` `tick` |
| ★ **Linux IME 감시**(09-27 · **가린 칸이 있는 창(로그인·입력 창)이 열려 있는 동안** `dbus-monitor --address $(ibus address)` 자식 1 + 읽기 스레드 1 · ibus 패널 `InputMode` symbol 한/EN → 전환 즉시 · 창보다 먼저 띄워 첫 포커스 재전송 = 초기값) · Linux 엔진 조회(`ibus engine`/`gsettings` 프로세스 · 500 ms 캐시 · 가린 칸 포커스 동안만) | 창이 닫히면 kill·wait = 0 · ibus/dbus-monitor 없으면 0(폴백 = 엔진 이름·토글 키·입력 종류) | `input.ime_hint_watch` · `input.ime_hint`(옛 `ui.*` = `RENAMED` · 11-01 정합) | on | on | **off** | `imewatch.rs` · `imestate.rs` |
| ★ 다중 열기 스레드 `multi-open`(journal 09-22 §30 · 열기 창에서 여러 파일 → **스레드 하나**가 고른 순서대로 읽어 자리 탭마다 결과) | 요청당 1개 · 파일 수 ≤ `file.open_max` · 끝나면 종료 · 동시 N개 없음 | `file.open_max`(1~50 · 기본 10) | 10 | 10 | 10 | `main.rs multi_open_start/multi_load_poll` |
| 파일 적재 스레드 `file-load`(59 §5-2 · 8 MB 이상 파일마다 1개 · 읽기 1 MB 덩어리 → 풀이 → 본문 준비) | 파일당 1회 · 끝나면 종료 · 피크 ≈ 파일 × (1 + 글자당 4 B) · 막이 보이는 동안만 프레임 생성 | `file.async_load_mb`(기준) · `file.load_progress_ms` · 취소 = Esc/탭 닫기 | — | — | — | `fileload.rs` · `main.rs load_file` |
| 되돌리기 히스토리(60 · 탭당) | 글자 = 지운 것만 + 연산 48 B · 묶음 96 B · 예산 넘으면 오래된 것부터 | `editor.undo_budget_mb`(64 · 0 = 무제한) · `editor.undo_max` | — | — | — | nexa-ctl `EditState::evict` |
| 되돌리기 기록 파일(60 §7 D-129 · `<설정 폴더>/undo/*.nsqu`) | 저장할 때 1회 쓰기(≤ 4 MB · UI 스레드 · tmp+rename) · 열 때 1회 읽기 · 실행당 첫 저장 때 오래된 파일 치우기 · 큰 파일 탭은 안 씀 | `editor.undo_persist`(off = 쓰기·읽기 0) · `editor.undo_persist_mb` · `editor.undo_persist_days` | — | — | — | `undofile.rs` |
| 호출 서명 조회(63 · T-151 — `EXEC 루틴(…)` 앞에서 카탈로그 질의: Oracle `ALL_ARGUMENTS` · PostgreSQL `pg_proc` · SQL Server `sys.parameters`) | **루틴당 1회**(세션 캐시 · 재접속 때 비움) · 타입이 필요한 바인드·`OUTPUT` 빠진 바인드·PG 바인드 인자가 있을 때만 · 실패는 조용히(종전 동작) | **`vars.signature_lookup`**(off = 질의 0 · 09-21 신설) | on | on | on | 러너 `infer_call_bind_types` · `nsql-catalog::routine_args` |
| PostgreSQL 커서 이름 풀기(T-150) | 결과의 글자 값이 커서 이름 꼴일 때만(앞 32행 · 63자 이하) `pg_cursors` 확인 **왕복 1** + 열린 커서마다 `FETCH`·`CLOSE` · 사용자가 실행한 문장 안에서만(스스로 만드는 트래픽 0) | **`pg.refcursor_expand`**(off = 추가 왕복 0 · 이름이 글자로 나온다 · 09-21 신설) | on | on | on | nsql-driver-pg `expand_refcursors` |
| PostgreSQL 결과 열 타입 조회(T-566 · 12-11) | 서버 커서를 쓰는 조회 1회당 **추가 왕복 2**(`SAVEPOINT nsql_describe` 1 + `FETCH FORWARD 0 FROM nsql_cur` 준비 1 · 실행 없음 · 해제는 첫 FETCH와 함께) · 실패하면 세이브포인트로 되돌리고 그 세션에서 끔 · 사용자가 실행한 문장 안에서만(스스로 만드는 트래픽 0) · 실측(협업 12-11 · 원격 PG · 120행) = execute 중앙값 켬 389 ms · 끔 250 ms(최소 302 · 150) | **`pg.describe_types`**(off = 추가 왕복 0 · 열을 글로 취급 = 수 열 필터 · 정렬이 글자 순) | on | on | on | nsql-driver-pg `cursor_types` |
| 편집 버퍼 `TextBuf`(59 §6 · 탭당) | 본문 UTF-8 + 갭(본문의 1/16 · 4 KB~4 MB) + 줄당 16 B · 줄별 폭·구문 상태 8 B/줄 · 보이지 않는 탭은 회수 때 갭을 접는다 | (회수 설정과 같음) | — | — | — | nexa-ctl `edit/textbuf.rs` |
| 막힘 감지 폴링(56 L3 · 메타 세션 1문장) | 미커밋 세션당 30s | `tx.block_poll_secs`(0 = 끔 · 향상 모드 0) | 30 | 30 | 0 | `App::tx_block_tick` |
| 실행 감시(134 §3 · 메타 세션 1문장 · 12-18) | 조용한 실행이 있을 때만 30s | `run.watch_secs`(0 = 끔) | 30 | 30 | 30 | `App::run_watch_tick` |
| 탐색기 유휴 워터마크(57 T2 · 스키마당 1행) | 300s · 유휴일 때만 | `meta.refresh_secs`(0 = 끔 · 향상 모드 0) · `meta.refresh_scope` | 300 | 600 | 0 | `App::meta_refresh_tick` |
| 탐색기 DDL 뒤 갱신(57 T1·T4 · 폴더당 1질의) | 사용자 실행에 딸림 | `meta.refresh_on_ddl` · `meta.refresh_on_missing` | 켬 | 켬 | 켬 | `App::meta_flush` |
| 탐색기 있음 신호 폴더 재조회(57 T4 성공 쪽 · 11-29 · T-138 · 폴더당 1질의 · 성공한 문장마다 이름 분석 = 순수 계산) | 폴더당 60초 1회(못 찾음 신호와 공용) · 같은 이름 1회 · 읽어 둔 폴더만 · 64 KB 초과 문장 제외 | `meta.refresh_on_missing`(끔 = 분석도 하지 않음) | 켬 | 켬 | 켬 | `App::meta_on_ok` · `Explorer::note_present` |
| 확장 저장소 읽기 스레드 `ext-index`(curl 자식 프로세스 · 50 §14) | 진행 중 1 · 사용자 동작(패널 열기·⟳)으로만 | `extensions.enabled`(끄면 패널·아이콘·읽기 전부 없음) | — | — | — | `App::ext_fetch_start` |
| (✅ 154차-a · T-450) 상태 있는 확장 인스턴스(`stateful` 메타 · wasm Store 유지 · 메모리 ≤ 16 MB/확장) | 쓰는 확장 수만큼 · 유휴가 지나면 버림(검사 = 명령 실행 때) | `extensions.stateful_idle_secs`(HIDDEN · 기본 300 · 0 = 안 버림 · V1-k 1초 실측 ✓) | — | — | — | `Registry::reap_idle` |
| (✅ 154차-b · T-450) 확장 사건 배달(`nx_ext_event` · edit/caret/doc · **view**(12-31 · T-587 = 본문이 `extensions.view_chars` 글자 이상인 문서에서 보이는 범위가 바뀌면 디바운스 뒤 한 번 · 편집 사건 대기 중에는 안 보냄 · 끄는 키 `extensions.view_chars=0`) · 구독 확장에만 · 이벤트 루프 틱 `ext_events_tick` · 호출당 연료 2e7 · 50 ms = **한 쌍** — ★ 12-29 D-611 ④: 연료 상한 = 설정 `extensions.event_fuel`(1,000,000~200,000,000 · 기본 20,000,000) · 시간 상한은 연료에 비례(50 ms × 연료 / 기본 · 하한 50 ms · 상한 500 ms = 10배 · 키는 하나 · 기본값에서는 종전과 같다 · 시간 초과는 종전대로 차단기에 센다) · ★ 12-28 T-587: 사건 연료 소진 = **문서별 건너뜀** — 한 번 소진된 문서에는 그 확장의 사건을 더 보내지 않는다(글자 입력마다 상한까지 태우지 않음 · 닫힘 사건 · 확장 다시 불러오기로 풀림 · 차단기에는 세지 않음 · 상태줄 안내 한 번)) | edit = 디바운스 + 문서 세대 · caret = 구간 변경 때 · doc = 탭 열기/닫기/활성 | `extensions.events`(HIDDEN · 마스터 스위치 · V1-l off = 사건 0 ✓) · `extensions.event_debounce_ms`(100 · 0~5000) | — | — | — | `app/extensions.rs` 사건 발행 |
| 개발 폴더 핫 리로드(11-05 · T-166) | 메인 창 포커스 복귀 때 dev_dir *.wasm stat N + 바뀐 파일만 읽기 · 배경 스레드 0 | `extensions.dev_reload`(끄면 수동 Reload만) | — | — | — | `App::ext_dev_reload` |
| (✅ 12-06 · T-166 ② · [131](131-ext-decorations.md)) 확장 장식 층(`nx_editor_decorate` · nexa-ctl `edit/deco.rs` · 탭마다 층 묶음 · 범위 16바이트 × 수) | 요청 = 명령 · 사건 `edit` / `doc` activate · `caret` 때만(페인트 때 확장 호출 0) · 편집마다 sync O(층의 범위 수) · 페인트는 보이는 줄만(이분 탐색) · 장식 0개 = 빈 목록 검사 한 번 · `edit`/activate 사건 본문 스냅샷 ≤ 1 MB 글자(`editor.read` + `editor.decorate` 선언 확장만) | `extensions.decorations`(on · 끄면 전 층 삭제 + 요청 버림) · `extensions.decoration_max`(5000 · 0~20000 · 확장 하나의 전 층 합) · 층 32 · 층당 범위 20,000 · 호출당 요청 16 · JSON 256 KB(상수) | — | — | — | `app/extensions.rs` `ext_apply_decos` · `ext_prune_decos` · `extensions/wasm.rs` |
| 공유 연결(서버당 DB 세션 1 + 워커 스레드 1 · DR-34) | 8 | `session.max_shared` | — | — | — | `App::new_shared` |
| 전용/개별 탭 세션(DB 세션 1 + 워커 스레드 1) | 8 | `session.max_private` · `session.private_connect` | — | — | — | `App::new_private` |
| 유휴 세션 닫기(서버 자원 회수 · 점검 30s 로컬) | 1800 s · 전용만 | `session.idle_secs`(0 = 끔) · `session.idle_shared` | — | — | — | `App::idle_tick` |
| 탐색기 자동 새로 고침 | `explorer.refresh_secs` | `explorer.auto_refresh` | 끔 | 끔 | 끔 | `Explorer` |
| 탐색기 노드 로드 | 펼친 노드만 | (구조 · 프리페치 0) | — | — | — | `Explorer::load` |
| 인텔리전스 메타(완성용 미리 읽기) | 접속 뒤 현재 스키마 메타 미리 읽기(켬일 때) | `intel.preload`(기존 키 · 11-21 D-483 = 원안 `intel.prefetch` 신설 안 함) | — | — | — | `Explorer::preload_meta` · BOOST 끔 |
| 실행 전 빠른 판정 | 신호등 비초록일 때 SYN 1 | `probe.enabled` | — | — | — | `Cmd::Run.preflight` |
| 자동 재접속 | 실행 시 1회 | `connect.auto_reconnect` | 켬 | 켬 | 끔 | 워커 |
| ★ 호출 뒤 미커밋 확인(11-15) = 수동 모드 CALL·EXEC·블록 뒤 확인 질의 1(같은 세션 · Oracle·SQL Server·PostgreSQL만) | 호출 1회당 1 | `tx.call_probe` | 켬 | 켬 | 켬(데이터 안전 표시 · `perf.boost` 대상 아님) | `nsql-run` `call_probe_due` |

### 3-2. NET ([26 §8](26-performance-architecture.md) 표 흡수)

| 부하원 | 지금 상한 | 키 | full | balanced | low | 근거 코드 |
|---|---|---|---|---|---|---|
| 객체 용량 질의(09-30) | 폴더 읽힐 때 1(스키마·종류당) | `explorer.sizes` | 켬 | 켬 | 끔(BOOST off) | `explorer.rs` `Req::Sizes` · `perf::BOOST` |
| 신호등 주기 확인 | 60 s · 창 열림 · 시도한 프로필 | `probe.enabled` `probe.interval` | 켬 60 | 켬 120 | 끔 | `ProbePolicy` |
| 실패 재확인 백오프 | 60 s × 2ⁿ · 5회 | `probe.retry_delay_ms` `probe.max_retries` | — | — | — | `ProbeEntry` |
| 프로브 동시 스레드 | 16 | `probe.max_inflight` | 16 | 8 | 2 | `ProbeHub` |
| 프로브 타임아웃 | `probe.timeout_ms` | `probe.timeout_ms` | — | — | — | `probe_once` |
| ICMP(TCP 실패 뒤) | 1 | `probe.icmp`(신설 · HIDDEN) | 켬 | 켬 | 끔 | `probe::ping` |
| 접속 테스트·접속 동시 | 4 · FIFO | `connect.max_concurrent` | 4 | 2 | 1 | `dispatch_attempts` |
| SSH 터널 프로세스(10-28 · 159차 · T-3 · ★ 162차 D-391) | `?ssh=` **대상당** `ssh` 1(세션 공유 · 마지막 세션 Drop = 종료) · 포워딩 대기 상한 · 재시도 0 · Windows Job = 앱과 함께 종료 · PID 원장 파일 `run/ssh-tunnels.pids`(줄 = 살아 있는 터널 수 · 기동 때 `cleanup_stale`) | `ssh.command`(빈 값 = 끔 · 고급) · `ssh.connect_timeout_secs` | `ssh` · 15 | `ssh` · 15 | `ssh` · 15 | `nsql-drivers::tunnel` |
| DNS 재풀이 | 프로브마다 | `probe.dns_cache_secs`(신설 · HIDDEN ·✅ 09-29 T-249 구현·재등록) | 0 | 300 | 3600 | T-63 잔여 |
| 드라이버 확장 다운로드(T-29 1차 · 10-22) | 사용자 명령(`nsql driver search/install/update`)만 · 색인 GET 1(nexa-sql `drivers/index.json` raw · ETag · 1시간 캐시 · D-349) · 자산 GET 3(같은 저장소 Releases `driver-*` pre-release) · API GET 1(필요할 때만) · 동시 1 · 재시도 없음 · 본문 1 GiB | `driver.http_timeout_secs`(30 · HIDDEN) · (자동 갱신 확인 `driver.check_updates` = 2차 · 끄는 키도 그때) | — | — | — | `nsql-net` · `ext::install` · 26 §8 |
| 접속 시 드라이버 자동 설치(D-350 C단계 · 10-23) | 사용자 접속 동작 안 1회(-1350일 때만) · 색인 1 + 자산 3 GET · 동시 1 · 재시도 = 설치 뒤 접속 1회 | `driver.auto_install`(기본 켬) · `driver.http_timeout_secs` | 켬 | 켬 | 켬 | `open_auto` · 26 §8 |
| 드라이버 갱신 확인(10-23 · fbe5001) | 하루 1회 · 색인 캐시 24시간 초과 + 확장을 쓰는 빌드/설치일 때만 색인 GET 1 · 자동 교체 없음(상태줄 안내만) | `driver.check_updates`(기본 켬) | 켬 | 켬 | 끔 | `app` 기동 뒤 유휴 |
| 접속 시 드라이버 자동 갱신(10-30 밤 · 185차 · D-423) | 사용자 접속 동작 안 1회 · 캐시 색인이 새 판을 말할 때만 자산 GET + 설치(디스크 = SxS 새 판 폴더 1) · 동시 1 · 재시도 없음 · 끄는 키 `driver.auto_upgrade` | — | — | — | — | — |
| 삭제 대기 드라이버 정리(10-23 · a888ae2) | GUI·CLI 기동 직후 1회 · 표식 파일 `drivers/.delete-pending` stat 1(없으면 끝) · 있으면 적힌 폴더만 삭제 | (끄는 키 없음 = 비용 stat 1 · 사용자 삭제 동작의 뒷정리) | 켬 | 켬 | 켬 | `ext::sweep_pending` |
| 다중 인스턴스 배가 | 인스턴스당 | (수용 · 26 §8 5항) | — | — | — | — |
| ClickHouse HTTP 드라이버(10-24 · T-415) | 상주 소켓 0 · 스레드 0(요청은 호출 스레드) · 요청마다 연결 | `db.statement_timeout`(공통 · 워커 취소 · 원안 표기 `db.query_timeout` = 없는 키 · 드라이버 자체 = 연결 15 s · 읽기 24 h 고정(설정 키 없음) · 11-01 정합) | — | — | — | `nsql-driver-clickhouse` |
| ★ 메타 3층 L1/L2([85](85-metadata-layers.md) · [84](84-explorer-search-index.md)) | L1 접속 직후 스키마당 1 질의(250 ms 간격) · L2 현재 스키마 컬럼 ≤200(300 ms 간격) · L3 회수 30 s 점검(질의 0) | `explorer.search_index` · `explorer.index_prefetch` · `explorer.index_idle_ms` · `meta.warm_columns_max` · `meta.detail_max/detail_ttl_secs/cols_ttl_secs` | on | on | prefetch off · warm 0 | T-219·T-221 |
| 드라이버 다운로드 직전 도달 게이트(11-10 · D-473) | 행위당 DNS 1 + TCP 1 · 스레드 = DNS 해석 1개(예산 뒤 방치 · 결과 버림) · 예산 1500 ms | `driver.net_check_ms`(0 = 끔) | 1500 | 1500 | 1500 | `ext::install::net_gate` · `nsql_net::probe_reachable` |
| ★ O-1 서버 변경 확인(11-23 · D-499 · [26 §8](26-performance-architecture.md)) | 수동 명령 1회 · 자동 = 오브젝트 탭 활성화 순간 + 탭당 최소 간격 · 접속한 서버에만 · 재시도 없음(30초 뒤 버림) | `history.server_check_secs`(0 = 끔) | 0 | 0 | 0 | `app/history.rs` `history_auto_check` |

### 3-3. CPU(+ 디스크)

- ★ L1 디스크 캐시(85 §9 · 09-25): 접속 때 `NSQL_HOME/meta/<해시>.names` 읽기 1 · L1 완성 때 쓰기 1(≤1 MB · 스레드 `nsql-metacache`) · 끄기 = `meta.disk_cache`.

| 부하원 | 지금 상한 | 키 | full | balanced | low | 근거 코드 |
|---|---|---|---|---|---|---|
| 미저장 파일 탭 백업 쓰기(10-31 · 192차 28차 · T-165 P3 ① · [70 §3·§4](70-autosave-and-restore.md)) | 스레드 `backup-writer` 1(작업 없으면 채널 대기 · CPU 0) · 틱당 만료분 최대 `project.backup_batch`(8)개 · 같은 탭은 큐에서 병합(변경 뒤 `project.autosave_change_ms` · 최대 `project.autosave_secs`) | `project.autosave`(off = 큐 미사용) · `project.backup_batch`(HIDDEN) · `project.unsaved_max_mb` | on 8 | on 8 | on 8 | `app/project.rs` `backup_tick` · `backups::Writer` |
| 구문 강조(탭 전체 재분석) | 큰 파일 단계로만 줄임(L2 = 평문) | `file.large_syntax_level` · `file.large_l1_mb`/`_l2_mb`/`_lines`(기존 키 · 11-21 D-483 = 원안 `editor.highlight` 신설 안 함 · 기능 상한이라 BOOST 제외) · ~~`editor.highlight_max_kb`~~(09-22 폐기) | — | — | — | `editors::make_box` · [72](72-size-limits-and-large-file-constraints.md) |
| Ctrl+D 전체 선택 검색 | 없음 | `editor.max_occurrences`(신설 · HIDDEN) | 10000 | 5000 | 1000 | `select_next_occurrence` |
| 결과 그리드 정렬·복사 | `grid.max_rows` 안 | (상한 공유) | — | — | — | `grid.rs` |
| 파일 대화상자 열거 | 배치 256 · 워커 | (구조 · 11-21 D-483 = 설정 아님 · 배치는 메시지 단위라 총 작업량 불변) | — | — | — | nexa-fs `lister` |
| 빈 폴더 셰브론 프로브 | 폴더마다 첫 일치 | `file.probe_chevrons`(신설) | 켬 | 켬 | 끔 | `ListOpts.skip_probe` |
| OS 아이콘 서비스 | 워커 1 · 캐시 512 · 12 ms/확장자 | `file.os_icons`(신설) | 켬 | 켬 | 끔(코드 도형) | nexa-fs `shell` |
| 파일 검색(T-81 · 12-18 실제 값으로 정정) | 설계 [36](36-find-in-files-and-project.md) · [135](135-search-ui-isolation.md) | `search.threads`(0 = 자동 = 논리 코어의 절반 · 상한 16 · `walk.rs` `thread_count`) `search.max_file_kb` `search.gitignore` · `search.max_matches`(100000 · 0 = 제한 없음 · 모드 무관 · `app/find.rs` · D-598) | 0 · 8192 | 0 · 4096 | 1 · 2048 | T-81 · T-574 |
| settings.json 감시 폴링 | 1 s stat 1회 · 열어 둔 뒤만 | (상한 불필요 · 11-21 D-483 = `settings.watch_ms` 만들지 않음 · T-298 실측 정착 구간 ≤ 0.035코어) | — | — | — | `json_tick` |
| 접속 테스트 스레드 | 요청당 1 | `connect.max_concurrent` | — | — | — | `spawn_test` |
| 워커 패닉 격리 | `catch_unwind` | (구조) | — | — | — | 워커 |
| 로그 창 줄 수 | 없음 | `log.max_lines`(신설) | 10000 | 5000 | 1000 | `log_win` |
| 실행 취소 깊이 | 없음 | `editor.undo_max`(신설 · HIDDEN) | 1000 | 500 | 100 | nexa-ctl `EditState` |
| ★ 구문 오류 원인 분석(T-372 · 10-20 · [117](117-syntax-error-cause-analysis.md)) | 구문 오류당 1회 · 구간 = 문장 하나 이하 · 낱말 20,000 · 예산 `editor.error_analyze_budget_ms` 20 ms · 서버 왕복 0(메타 캐시만) | `editor.error_analyze`(on/off) · `editor.error_analyze_budget_ms`(1~500 · ADVANCED) · 향상 모드 = `perf::BOOST` 강제 off | on 20 | on 20 | on 20(BOOST = off) | nsql-script `errsuspect::analyze` · `app/errsuspect.rs` |
| ★ 아이콘 마스크 선굽기 스레드 `nsql-icons`(09-25부터 · 10-26 139차 등재 · T-430) | 기동 직후 일회성 스레드 1(활동 막대 5 + find_objects · variables · undo · redo 등을 먼저 · toolicons `memo` 칸마다 OnceLock = 굽는 중이면 대기 · 중복 래스터 0) · 끝나면 종료 | `ui.icon_prewarm`(Bool · 기본 on · HIDDEN · Appearance · 끄면 각 아이콘을 첫 표시 때 UI 스레드가 굽는다 = Release ≈84 ms · Debug ≈1.2 s) | 켬 | 켬 | 켬 | `main.rs` 스레드 생성(설정 직후) · `toolicons::prewarm` |
| ★ 결과 내보내기 "조회된 행만" 스레드 `result-export`(11-04 · D-448 · [journal 11-04 §0](journal/2026-11-04.md)) | 요청당 1(끝나면 종료 · 상주 0) · 입력 = 그리드 뷰 스냅숏(Arc · 복사 0) · 청크 10,000행마다 취소 깃발 | `export.source`(`requery` = 스레드 0 · 워커 스트리밍) | — | — | — | `app/export.rs::spawn_fetched_export` |
| ★ Import 창 살펴보기 스레드 `import-inspect`(11-04 · T-8 ⑥ · [127 §2-2](127-data-import-design.md)) | 원료 옵션 변경당 1(끝나면 종료 · 뒤늦은 응답은 순번으로 버림) · 읽는 양 = 표본 `import.sample_rows`(1000 · 0 = 전부)행 + 미리보기 `import.preview_rows`(100) · xlsx는 시트 범위를 메모리에(셀 수 비례) · JSON 배열은 파일 전체(`import.json_max_mb` 256 상한 · 초과 = 거절 + JSON Lines 안내 — 배선 = ⑦) | `import.sample_rows` `import.preview_rows` `import.json_max_mb` | 1000 · 100 | 1000 · 100 | 200 · 50 | `app/import.rs::spawn_inspect` · `nsql_run::bulk::inspect_source` |
| ★ 로컬 히스토리 디스크 쓰기(C-1 · 11-06 · [19 §3](19-compare-git-and-object-history.md) · [journal 11-06 §3](journal/2026-11-06.md)) | 파일 저장 때 1회(`save_to` 성공 뒤 · 새 스레드 0 · 내용 해시가 직전 시점과 같으면 쓰지 않음) · 위치 `NSQL_HOME/history/files/<fnv64>/<stamp>_<tag>_<hash>.sql` · 항목당 `history.max_per_item`(50)개 · 전체 `history.max_mb`(200 MB) 넘으면 오래된 것부터 정리 · git 거터는 기존 `gitstat` 감시 스레드의 HEAD 본문을 둘째 기준선으로 쓰므로 새 부하원 아님(끄기 = `editor.git_gutter`) | `history.enabled` · `history.max_per_item` · `history.max_mb` | on · 50 · 200 | on · 50 · 200 | on · 50 · 200 | `history.rs` · `app/history.rs` `history_on_save` |
| ★ AI CLI 미리 띄우기(11-12 · 86eeac21 · [110 §16-6](110-ai-assistant-plugin-design.md)) | CLI 모드 세션에서 작성 상자에 글을 치기 시작하면 CLI 프로세스(claude 또는 codex) 1개를 미리 띄움 · 세션당 1회 · 이미 살아 있거나 턴 중이면 안 띄움 · 요청은 보내지 않음(사용량 0) · 모의(`NSQL_AI_MOCK`)는 제외 | `ai.prewarm`(기본 on · off = 보낼 때 띄움) | on | on | on | `app/ai.rs` `ai_prewarm` |
| ★ AI 자식 종료 대기 스레드 `ai-reap`(11-14 · a80ed442) | ■ · 세션 전환으로 `Host::stop()`이 CLI 자식(claude·codex)을 끊을 때 1개 · 일회성(`kill`은 UI 스레드에서 동기 · `wait()`만 이 스레드로 넘겨 UI 멈춤 제거) · 끝나면 종료 · 상주 0 | 없음(구조 · 자식이 있을 때만 생긴다) | — | — | — | `ai/host.rs` `stop` |
| ★ AI 자식 작업 개체(Windows Job Object · 11-20 · T-479 · 028661f5) | CLI(claude) · Codex app-server · 모델 목록 조회 자식 **하나당 핸들 1**(`nsql_ext::procjob::KillJob` · 띄운 직후 `attach` · `reap`/`Drop`에서 닫음 · `KILL_ON_JOB_CLOSE`) · 스레드·폴링 0 · Unix = 빈 값(프로세스 그룹) | `ai.enabled`(off = AI 자식을 띄우지 않으니 핸들 0) | — | — | — | `nsql-ext/src/procjob.rs` · `ai/host.rs` |
| ★ AI 파일 도구 디스크 I/O(12-06 밤 · 29fbd4ef · T-562 · [110 §21](110-ai-assistant-plugin-design.md)) | AI가 `read_file` · `write_file` · `edit_file`을 부를 때만 1회 동기 읽기 · 쓰기 · 기준 폴더 안만 · 상한 = 읽기 응답 256 KB · 쓰는 글 1 MB · 대상 파일 8 MB(넘으면 거절) · 쓰기는 승인 카드 뒤 · 스레드 · 상주 · 감시 0 | 없음(구조 · AI 도구 호출 때만 · 상한 = 코드 상수) · 탭 경로로 되돌림 = `ai.edit_in_tabs` on | — | — | — | `ai/files.rs` · `app/ai_files.rs` |

> **부하원 등재(12-22 · T-579)**: 패닉 기록(`crates/nexa-sql/src/crashlog.rs`) — **디스크** = 패닉이 났을 때만 설정 폴더 `crash/panic-<unix ms>.txt` 한 파일(수 KB · 역추적 포함) · 평소 쓰기 0 · 스레드 · 타이머 · 네트워크 0(전송 없음) · **상한** = 20개(오래된 것부터 삭제 · 구현 상수 `KEEP`) · **끄는 설정 키 없음**(개발 판단 12-22 — 패닉 훅 안에서 설정을 읽다 다시 패닉하면 프로세스가 abort한다 · 기록이 없으면 GUI 판은 원인이 남지 않는다 · 사용자 확인 대기).

### 3-4. GFX(화면 · "GPU")

| 부하원 | 지금 상한 | 키 | full | balanced | low | 근거 코드 |
|---|---|---|---|---|---|---|
| 애니메이션 프레임 간격 | 33 ms 고정 | `ui.max_fps`(신설 · 60/30/15) | 60 | 30 | 15 | `about_to_wait` `from_millis(33)` |
| ★ 보조 창 애니메이션 프레임(객체 찾기 검색 중 · 10-16 58) | **16 ms에 한 번**(`findobj_next_frame`) · 종전 = `about_to_wait`마다 → Windows에서 메인 창 WM_PAINT 굶김(57 s) | (구조 · 61 §2-2-b 17) | — | — | — | `app/event_loop.rs` `about_to_wait` |
| hover 페이드(행·버튼·콤보) | `ui.fade_fast/slow` · 의도 70 ms | `ui.animations`(신설 · auto/on/off · auto = OS 동작 줄이기) | auto | auto | off | `IntentFade` |
| 스크롤바 페이드·숨김 | `HIDE_MS` | `ui.animations` | — | — | off | nexa-ctl `scroll` |
| 캐럿 깜빡임 | 500 ms | `editor.caret_blink`(신설) | 켬 | 켬 | 끔 | `next_blink` |
| 드래그 자동 스크롤(T-158 · 09-21) | 50 ms · 걸음당 1~12줄 | `ui.max_fps`(프레임 상한) | 켬 | 켬 | 켬 — **드래그 선택 중 + 포인터가 편집기 위/아래 밖일 때만** 돈다(새 타이머·스레드 0 · 놓으면 0) | nexa-ctl `TextBox::tick` · `drag_autoscroll_active` |
| 로딩 점 애니메이션 | 300 ms | `ui.animations` | — | — | off(고정 "Loading…") | `explorer` · `FilePicker` |
| 툴팁 | `ui.tooltip_delay_ms` · `tabs.tooltip` · `explorer.tooltip` ✅ 09-29 T-249 구현·재등록 | 기존 | — | — | — | — |
| 슬라이드(패널) | `ui.slide_ms` | `ui.animations` | — | — | 0 | `conn_win` |
| ★ **플래시 메시지**(09-27 · nexa-ctl `Flash` · 클릭 복사 "복사됨" 등 · 유지 + 페이드 동안 **프레임마다** 그 창만 다시 그림 · 타이머 0) | 끝나면 0 | `ui.flash_hold_ms`(2000) · `ui.flash_ms`(3000) | 2000/3000 | 1000/1500 | **300/200** | `license_win.rs` · nexa-ctl `controls/flash.rs` |
| ★ 진행 막 · 토스트의 다시 그리기 박자(12-18 · T-575 · T-576) | **그림이 바뀔 때만**: 접속 중 막 250 ms · 파일 적재 막 50 ms · 시간 토스트 = 수명의 1/100(33~250 ms) · 고정 토스트 = 한 번 · 종전 = 떠 있는 동안 쉬지 않고 그려 CPU 1코어 | (구조 · [30 §2](30-architecture-patterns.md) `Pace`) · 실행 카드 = `run.toast_tick_ms`(100 · D-601 대기) | — | — | — | `pace.rs` · `conn_win.rs` `tick_veil` · `app/files.rs` `file_loads_poll` · `toast.rs` `tick` |
| 토스트 남은 시간 표시(왼쪽 상태 막대가 위에서부터 옅어짐 + 카드 진척 페이드 · 09-22) | 수명의 1/100마다(33~250 ms · 12-18 T-575 · 종전 30ms 틱) · (실행 카드는 끝난 뒤 카운트다운 동안만 · 새 타이머 0) | `ui.toast_progress`(신설) · `ui.toast_fade_to`·`ui.toast_bar_spent`(HIDDEN) | 켬 | 켬 | **끔**(향상 모드 = 종전 마지막 300ms 페이드만) | `toast` · `runtoast` |
| 다시 그리기 단위 | 창 전체 · ✅ 11-21 캐럿 깜빡임만 편집기 영역(T-224 · 켬일 때) | **`gfx.partial_redraw`**(Bool · 기본 **끔** · 성능 분류 · 사용자 D-482) — 끄면 종전대로 전체 | 끔 | 끔 | 끔 | `app/damage.rs` `redraw_rect`/`frame_plan` · `app/paint.rs` 클립 · `present.rs` `present_damage` |
| 글리프 서브픽셀(1/3 px) | `ui.text_snap` 끔일 때만(Windows 기본 snap 켬 = 사실상 끔 · mac/Linux 기본 끔 = 켬) | `ui.text_snap`(기존 키 · 11-21 D-483 = 원안 `ui.text_subpixel` 신설 안 함 · 글자 품질이라 BOOST 제외) | — | — | — | nexa-gfx `GlyphKey.sub` |
| 아이콘 사전 스케일 캐시 | 크기별 | (구조) | — | — | — | `IconImage::resized` |
| DBMS 아이콘 PNG 디코드 + 축소(10-04) | 처음 보일 때 1회(지연 디코드 · 64/20 원본 → 표시 크기) · 그 뒤 캐시 | (구조 · 키 없음 — 아래 3-6) | — | — | — | `dbms_icons::image` · `explorer.rs` `draw_brand` |
| HiDPI 배율 | OS | (구조) | — | — | — | `set_scale` |
| 반투명 선택(D-54) | 미정 | `editor.selection_alpha`(D-54) | — | — | 불투명 | D-54 |
| 줄 끝 라벨 Ctrl 홀드 합성(10-13 ✅ 구현 · [111](111-inline-labels-and-ctrl-hold.md) §7 · T-337·T-338) | 사건당 1회(Ctrl 누름/뗌·문장 이동·스크롤·메타 갱신·북마크 변경) · 범위 기본 문장 · `document`는 `objlink.max_kb` 공유 · 코멘트 = 캐시만 + Ctrl 순간 워머 1회 | `ctrl.bookmark_label` · `ctrl.desc_inline` · `ctrl.bookmark_scope` · `ctrl.desc_scope` | 켬 | 켬 | 끔(향상 모드 FORCED · 큰 파일 모드 끔) | `app/inline_labels.rs` `inline_sync`/`inline_tick` · 순수 `wanted`/`compose` |

### 3-5. UI(반응·입력)

| 부하원 | 지금 | 키 | 비고 |
|---|---|---|---|
| hover 의도 판정 | 70 ms | `ui.hover_intent_ms` | 마우스 이동은 목표 덮어쓰기만(큐 0) |
| 더블클릭·툴팁 지연 | `ui.dblclick_ms` `ui.tooltip_delay_ms` | 기존 | — |
| 긴 작업 표시·해제 | Loading… · 즉시 Disconnect | (S-13) | 09-16 11차 |
| 아웃라인 커서 추종(10-24 · T-422 · D-357 · 855b9ad6) | 틱에서 **캐럿이 바뀔 때만** · 심볼 byte 구간 이진 탐색 1회 · 선택·reveal · 패널이 보일 때만 · 재계산 = 기존 rev 비교 | `outline.follow_caret`(on) | 끄면 0 |
| 편집기 줄 변경 표시(기준선 비교 · 10-25 · T-145 · nexa-ui 0750d98) | 리비전이 바뀐 첫 그리기에서 **바뀐 줄만** 다시 해시(`TextBuf::changes_since` 소비자 `LineHashCache`) + 해시 열 비교(앞뒤 공통 잘라내고 가운데만) · 기록 끊김/epoch이면 전부 1회 | 줄 번호 여백 변경 표시 설정(기존) · 큰 파일 모드 = 끔 | 메모리 = 기준선 8 B/줄 + 현재 8 B/줄(종전 기준선 본문 사본 제거 → 순감) · 4만 줄 입력 몫 ≈ 4.8 → 0.6 ms |
| 편집기 괄호 짝 표(10-26 · T-145 · nexa-ui a06600c) | 리비전이 바뀐 첫 그리기에서 `changes_since` 최소 줄 앞 **64줄 체크포인트부터 재스캔**(강조기·옵션 서명이 다르면 전체) · finish = O(n) 병합(정렬 없음) | `editor.bracket_*`(기존) · 큰 파일 `max_chars` 상한 | 체크포인트 = 64줄마다 stack·floors·hl state 사본(작음) · 2만 줄 전체 105→68 ms · 재개 11 ms |
| 아웃라인 그리드 컬럼 목록(10-25 · T-423 ② · 4d160da9) | 포커스가 그리드로 바뀌거나 **세대 열쇠(탭 \| GRID_KEY_BIT · `result_gen`)가 바뀔 때만** 열 목록 재구성(열 수 n · 결과 행은 안 읽음) · 같은 열쇠면 비용 0 · 패널이 보일 때만 | `outline.grid_columns`(on) | 끄면 0 |
| IME | OS | — | — |

### 3-6. MEM(캐시 상한)

| 캐시 | 상한 | 키 | 회수 시점 |
|---|---|---|---|
| 글리프 비트맵(nexa-gfx) | 8192 | `ui.glyph_cache`(신설 · HIDDEN) | 초과 시 전체 비움 · ★ 12-27(T-578 B7 · nexa-ui bfe0a3b · 2f0a884b) = 주기 · 수동 `mem_trim`과 메모리 창 [힙 정리] 버튼(`mem.trim`)이 글꼴 넷의 캐시를 놓는다(`Font::trim_caches` · "release" 회수는 제외) — 다음 그리기에서 보이는 글자만큼 다시 찬다 |
| GDI face(HDC·HFONT·32bpp DIB ≈ em×3 × em×2 px · 스레드 로컬 · nexa-gfx `gdi.rs`) + 전진 폭 캐시 | face × 크기 × 굵게(≤ 수십) · 전진 폭 face×em×문자×굵게 · 글리프 비트맵은 rgb 3바이트/px · ★ 전진 폭 캐시 상한 = **16,384항목/글꼴 인스턴스**(`ADV_CACHE_MAX` · Windows · macOS 두 자리 · 12-27 T-578 B7) | `ui.text_gdi`(끄면 0) · 전진 폭 상한은 상수(설정 키 없음) | GDI face = 프로세스 종료(44·46차) · 전진 폭 캐시 = 삽입 직전 상한을 넘으면 통째 비움 + 주기 · 수동 `mem_trim` · [힙 정리] 버튼("release" 회수 제외 · 12-27) |
| DBMS 아이콘(10-04) — 디코드 캐시(스레드 로컬 `HashMap`) + 탐색기 `BrandCache` | 명시 상한 없음 · 자연 상한 = 화면에 나온 DBMS 종류 × 테마 2 × 원본 2 × 표시 크기(보통 수 개 · 1장 ≤ 64×64 RGBA 16 KB) | 없음 — **자연 상한으로 충분**(10-04 개발 세션 판정 · 화면에 나온 DBMS만 · id × 테마 2 × 원본 2 × 표시 크기 · 설정 키 두지 않음) | 프로세스 종료 |
| OS 아이콘 RGBA(nexa-fs) | 512 | `file.icon_cache`(신설 · HIDDEN) | LRU · 프로세스 종료 |
| 파일 대화상자 목록·프로브·아이콘 사본 | 폴더 1개 분 | — | 대화상자 닫힘(Drop) |
| 결과 셋 | **편집기 탭당 그리드 1**(13차 · `grid_stash`) · 각 ≤ `grid.max_rows` | `grid.max_rows` | 다음 실행 · 탭 닫힘(즉시) |
| 로그 창 | (신설 상한) | `log.max_lines` | 초과 시 앞에서 버림 |
| 실행 취소 | (신설 상한) | `editor.undo_max` | 탭 닫힘 |
| ★ AI 대화 줄 배치 캐시(11-14 · a80ed442 · [110](110-ai-assistant-plugin-design.md)) — 세션별 배치 `stash` + 메시지별 코드 블록 `mcodes` | 세션 `ai.layout_cache_sessions`개(기본 6 · 0~32) · 한 세션 = 그 대화의 배치 줄 전부(협업 실측 2000메시지 첫 배치 ≈52 ms · Debug) | `ai.layout_cache_sessions`(0 = 끔 · 돌아올 때마다 다시 배치) | 상한 초과 = 오래된 세션부터 버림 · 프로세스 종료 |
| ★ Intel 문서 캐시 `DocCache`(탭별 아웃라인 · 낱말 ≤ 5000개 · `intel.rs`) | 32항목(넘으면 retain) | 없음(자연 상한 = 열린 탭 · 32) | **탭 닫힘(12-20 2b4dde65 `Intel::retain_tabs`)** · 32 초과 |
| 최근 파일·폴더 | `file.recent` 개수 | 기존(10) | — |
| 탐색기 노드 | 펼친 것만 | — | 접기/해제 |
| 폰트 mmap | 파일 기반(공유 페이지) | — | 26 §7 착시 주의 |

### 3-7. ★ 기능 성능 프로파일 — 기능 하나가 무엇을 쓰는가(사용자 09-22)

> **왜 표가 하나 더 필요한가**: §3-1~3-6은 *부하원*(스레드·소켓·캐시)을 도메인별로 모은 표다. 사용자가 요구한 점검 차원은 그보다 넓다 — *"프로세스 & 쓰레드 적용 · 기능이 메인 프로세스에 영향을 미치는지 · 로딩된 상태에 대한 데이터 구조 및 재사용성 · 파일 및 메모리 사용량 · I/O"*. 그래서 **기능 단위**로 그 답을 한 줄에 적는다. 새 기능은 [71 §5](71-performance-review-process.md)의 체크리스트를 채우고 여기 한 줄을 남긴다.
>
> 열 뜻: **스레드/프로세스** = 이름 있는 작업 스레드나 자식 프로세스(없으면 UI 스레드) · **메인 영향** = UI 스레드를 잡는 시간과 범위(창 전체 / 그 탭 / 없음) · **적재 구조·재사용** = 켜져 있는 동안 무엇을 몇 벌 들고 있나(복사인가 공유인가) · **회수** = 언제 놓나.

| 기능(들어온 차수) | 스레드/프로세스 | 메인 영향 | 적재 구조 · 재사용 | 파일·I/O | 회수 | 끄는 키 | 향상 모드 |
|---|---|---|---|---|---|---|---|
| **결과 데이터**(DR-33 · 52차) | 워커 스레드가 받아 채널로 | 수신 0(소유권 이동) · 그리기는 보이는 행만 | `ResultData` = `Arc` 세그먼트 **한 벌** · 그리드·복사·텍스트 보기·CLI 렌더러는 `RowSource` **인덱스 뷰**(복사 0) · 셀당 ≈ 61 B | — | 다음 실행 · 탭 닫힘(즉시) | `grid.max_rows` · `grid.result_tabs` | `grid.result_tabs=off`(들고 있는 결과 수 억제) |
| **세션 컨텍스트**(DR-34 · 56~62차) | 세션마다 `nsql-worker` 1(+ SQLite는 `nsql-sqlite` 1) | 없음(문지기 `gate_open`만 UI에서) | 세션별 상태는 `Sess`에(App에 두지 않는다) · 서버별 메타는 `ExplorerSet`이 **공유** | — | 유휴 닫기 · Disconnect | `session.max_shared/max_private/idle_secs` | — |
| **편집 버퍼 `TextBuf`**(T-142 · 84차) | 없음(UI 스레드) | 입력당 ≤ 3~8 ms(70만 줄) | UTF-8 본문 **한 벌** + 갭(1/16) + 줄 표 16 B/줄 · 줄별 폭·구문 상태 8 B/줄 · **세대(rev)로 캐시 무효화** · 본문 전체를 `Vec<char>`로 뜨지 않는다 | — | 보이지 않는 탭은 갭을 접는다 | (회수 설정) | — |
| **되돌리기 = 연산 기록**(83차) | 없음 | 묶음당 0.07 ms | `Op{pos, remove_n, insert}` — **지운 글자만** 저장 · 스냅숏 0 · 예산 넘으면 오래된 것부터 | 기록 파일 `undo/*.nsqu`(저장 때 1회 · 열 때 1회) | 탭 닫힘 · 예산 축출 | `editor.undo_budget_mb` · `editor.undo_persist` | `editor.undo_persist=off` |
| **큰 파일 모드 · 탭 격리 적재**(82~84차) | 파일당 `file-load` 1(8 MB 이상) | **0 ms**(옮겨 넣기) · 진행 막은 **그 탭에만** · 다른 탭은 그대로 | 읽은 버퍼가 그대로 본문(사본 0 · UTF-8·LF면 재사용) · 준비본 문자열을 그리기 캐시가 그대로 씀 | 1 MB 덩어리 읽기 | 탭 닫으면 기준선 | `file.async_load_mb` · `file.large_*` | 큰 파일 **단계**가 맡는다(향상 모드 아님) |
| **탐색기 검색 인덱스 L1 + 검색 판정**(T-219·T-221 · 100차 · 84·85) | 탐색기 메타 스레드(`tx_bg` 우선순위 큐) · 판정도 그 스레드(`Req::Search`→`Resp::Hits`) · 디스크 캐시 `nsql-metacache` 1회 | UI = 결과 반영만(`refilter` O(n) · 09-25 92 → ≤ 5 ms) · 애니메이션 프레임 ≤ 28 ms(26 §7-12 s10) | L1 이름 = `MetaStore` **한 벌**(28 스키마 2.4 MB · 검색 스레드 사본 `l1_names`는 세대 열쇠) · 부분 폴더 `n/?` | `NSQL_HOME/meta/<해시>.names` ≤ 1 MB(85 §9) | L3 TTL·상한(`meta.detail_max/…ttl_secs`) · 접속 해제 | `explorer.search_index` · `explorer.index_prefetch` · `meta.disk_cache` | prefetch off |
| **L2 컬럼·코멘트 워머**(T-221 · §212) | 같은 백그라운드 세션(한 번에 하나 · `meta.warm_idle_ms` 간격) | 0(도착 = `set_columns`/`set_schema_comments` 원자 교체) · 진행 중 프로세스 CPU +70 ms/초(26 §7-12 s9↔s9b) · 끝나면 0 | `Snapshot.cols`/`col_comments` **한 벌** · 패널·인텔리센스는 스냅샷을 읽는다 | 스키마당 질의 2(코멘트 · 시작 = 접속 직후 현재 스키마(`arm_warm` · 10-21) + 관계 폴더가 읽힌 스키마) · 테이블당 1(컬럼) | `cols_ttl_secs` · 접속 해제 | `meta.warm_columns_max`(0 = 끔) · `meta.warm_comments` | 둘 다 off |
| **객체 상세 패널**(T-223 · 86) | 없음(탐색기 메타 스레드로 `Req::Details/Comments` 1 왕복) | 그리기 = 텍스트박스 한 개(`preview_box`) · 선택마다 왕복 0(메타·테이블 단위 코멘트 캐시) | 서버 칸 `detail_cache`(섹션 · 열쇠 = 대상 · `MetaDetail` 원장 등재 §219) · 재선택 왕복 0 · 새로 고침 4경로 `dirty` | — | 유휴 30초 틱: TTL(`meta.detail_ttl_secs`) 미사용 제거 · `meta.detail_max` LRU · 접속 교체 = 전부 | `explorer.details` · `meta.detail_ttl_secs` · `meta.detail_max` | — |
| **JOIN 조건 조각**(T-178 · 76 §16 · 10-05) | 없음 — 제약 조회는 기존 `explorer.request_detail`(탐색기 메타 세션 · 테이블당 1 왕복 · 결과는 상세 캐시에 남음)을 재사용 · 새 스레드·새 접속 0 | `ON` 빈 자리에서 완성을 부를 때만(지연 로딩) · 이미 있으면 왕복 0 | `intel.join_fk`(끄면 조각도 요청도 없음) · `intel.enabled` |
| **참조 행 보기 · FK 열 표시**(T-180 ⑥ · 96 §7 · 10-05) | 없음 — 단일 테이블 결과가 올 때 테이블 제약 1회 요청(`grid_fk_sync` → 기존 `request_detail` · 상세 캐시에 남아 같은 테이블은 왕복 0) · 따라가기 = 보통 조회 1회(문지기 경유 · 새 결과 탭) | 결과 도착·메타 도착·설정 변경 때만 | `grid.fk_follow`(끄면 요청도 않음) |
| **머무름 툴팁**(T-179 ③ · 96 §7 · 10-05) | 없음 — 타이머 = 사건 루프 틱 1건(`hover_due`가 None이면 깨우지 않음) · 분석은 Ctrl 링크 분석을 재사용(메타 스냅숏 읽기만 · 왕복 0) | 포인터가 멈춘 뒤 `objlink.hover_ms` 한 번 · 측정 = 툴팁이 뜬 채 유휴 10 s CPU 0~31 ms(빈 자리와 같음) | `objlink.hover_ms` 0 · `objlink.enabled` |
| **그리드 데이터 편집**(T-182 · 87 · 100차) | 없음(UI 스레드 · 적용은 워커 세션 1 왕복 묶음) | 편집 상자 1개 · 덧그림 = 바뀐 셀만(`ChangeSet` BTreeMap) · 페인트 추가 비용 = 행당 상태 조회 O(log n) | 원본 세트는 그대로(DR-33) · 변경 집합 한 벌 · 복사는 선택 크기 스냅숏 | — | 적용 성공/재조회/결과 교체 시 즉시 | `grid.edit` · `grid.paste_max_rows` | — |
| **SQL Preview 모달**(T-205 · 83 §4) | 없음(생성 = 메타 스레드 1 왕복 · DBMS_METADATA) | 창 하나 = IOSurface 2벌 **+25 MB**(26 §7-12 s12) | 본문 = 편집기와 같은 상자(`preview_box` · 읽기 전용) | 파일로 저장 1회 | 창 닫힘(즉시) | — | — |
| **메모리 회수**(83차) | 없음 | 유휴에 수 ms | — | — | 놓은 1초 뒤 1회 + 유휴 300 s | `mem.trim_on_release` · `mem.trim_secs` | — |
| **외부 파일 변경**(81차) | `file-watch`(보이는 탭만) | 폴링 0(stat 서명) · 달라졌을 때만 읽기 | 저장본 사본 1(병합용 · 큰 파일은 안 만든다) | stat 2 s · 변경 시 읽기 | 탭 닫힘 | `file.external_change` · `file.external_poll_ms` | `file.external_poll_ms=0` |
| **변수 관리**(88~89차) | 없음 | 문장 준비 1.2 µs | `VarStore` 계층(전역 ▸ 파일 ▸ 실행) · 값 상한 `vars.max_value_kb` · 서명 캐시는 **루틴당 1회**(세션 안) | 보존 파일 `vars/<해시>.sql`(실행당 ≤ 1회) | 재접속 때 서명 캐시 비움 | `vars.persist` · `vars.signature_lookup` | 제외(결과가 바뀐다 — §4-6) |
| **검색어 이력**(99차 · journal §119) | 없음(UI 스레드) | 기록할 때(Enter/실행/필터 포커스 잃음) 한 번 · 되부르기 = 메모리 조회 | 상자 9 × ≤ `search.history_max`(20) 문자열 — 수 KB | 파일 1 `search-history.json`(바뀔 때만 통째로 씀 · 임시 파일 → rename) | 앱 수명 동안 메모리 | `search.history_max`(0 = 끔 · 기록·파일 쓰기 없음) | 등재 안 함(설정 파일 급 · 상주 0) |
| **프로젝트 자동 저장 캡처**(09-30 · 72 §3) | 없음(UI 스레드 · 틱) | 바뀐 탭만 앵커 재계산(버퍼 줄 조회 · 전체 줄 사본 0) · 스냅숏·디스크 해시 = 본문 세대·파일 시각이 같으면 생략 | 탭별 기억 `capture_cache`(앵커 3줄 + 키) · 미저장 본문은 탭당 ≤ `project.unsaved_max_mb` | 스냅숏 = 바뀐 탭만 1회 · 프로젝트 파일 = 문서가 달라졌을 때만 | 탭 닫힘 = 기억 제거 | `project.autosave*` · `project.unsaved_max_mb` | — |
| **프로젝트 다중 인스턴스 동기화**(11-19 · [67 §9](67-project-workspace.md)) | 없음(UI 스레드) | 메인 창 포커스 때 + 프로젝트 쓰기 직전에 파일 서명 확인 1회(stat) · 서명이 바뀌었을 때만 읽기 + 3-way 계획(항목 단위) | 기준본 = 마지막으로 읽거나 쓴 문서 한 벌(`project_last_json`) | 읽기 = 바뀌었을 때만 · 쓰기 = 임시 파일 + 바꿔치기 · 자동 저장은 우리가 바꾼 것이 있을 때만 | 프로젝트 닫힘 | `project.external_change`=off | — |
| **SQL 포맷**(09-30 · 72 §2 · [95](95-sql-formatter.md)) | 없음(UI 스레드 · 명령 때만) | 상한 안 = 대상만 포맷 · 넘으면 캐럿 앞뒤 256 KB 창에서 문장만 | 대상 글 사본 1 | — | 즉시 | `format.max_kb` · 큰 파일 L1 | — |
| **필터 값 목록 만들기**(12-29 · T-284 · 052cc24f · [103 §3-0](103-filter-values-and-fetch-under-filter.md)) | 없음(UI 스레드 · 팝업이 열려 있고 다 만들지 못한 동안만 호스트 빠른 타이머) | 한 번 ≤ `grid.filter_values_budget_ms`(30 ms)씩 가져온 행을 훑음 · 다 만들면 0 | 고유 값 글 한 벌 + 해시 지도(100만 고유 ≈ +100 MB) · 소문자 사본 없음 · 팝업을 닫으면 해제 | — | 팝업 닫기 | `grid.filter_values_budget_ms` · `grid.filter_enabled` | 실측 = journal 12-29 §30 |
| **필터 값 목록 서버 읽기**(12-10 · T-284) | 세션 워커(새 스레드 없음 · `Cmd::Distinct`) | 없음(응답 때 목록 교체) | 고유 값 ≤ `grid.filter_server_values_max`(1,000) 글 · 팝업이 닫히면 버림 | 서버 조회 1(누를 때만) | 팝업 닫기 · 다른 열 | `grid.filter_server_values_max`(누르지 않으면 0) | — |
| **그리드 정규식 필터 조회 SQL**(09-30) | 없음 | 값 목록이 필요할 때만 해시 집합 O(n) · 상한+1에서 멈춤 | 고유값 ≤ `grid.filter_list_max`+1 | — | 즉시 | `grid.filter_list_max` | — |
| **★ 프로젝트 탐색기**(93차 · [67 §4-1](67-project-workspace.md) · **99차 워커 열거** journal §120 · ★ 12-05 = 같은 `nsql-parwalk` 열거를 **Go to Anything(Ctrl+P)도 씀** = 아래 행) | **필터 열거 워커 `nsql-parwalk` 코디네이터 1 + 워커 `project.scan_threads`(기본 4 · 0 = 코어/2 · 상한 16) — 필터를 칠 때만 뜨고 열거가 끝나거나 취소되면 전부 종료(상주 0)** | 펼칠 때 그 폴더 1회 열거 · **필터를 칠 때** 아직 안 읽은 폴더를 워커가 병렬로 훑고 UI 틱이 6 ms 예산 안에서 합친다 | 트리 노드 = 펼친 것 + 필터로 찾은 것만(**지연 열거**) · `project.scan_max` **0 = 무제한**(> 0 = 메모리 보호 상한에서 멈추고 안내) | 프로젝트 파일 JSON 1(열 때) · 폴더 `read_dir`(펼칠 때 · 필터 열거는 워커) | 패널을 닫아도 노드는 유지(다시 열 때 재사용) · 프로젝트를 닫으면 버림 · 필터를 비우면 열거 취소 | `project.scan_max`(상한) · `project.scan_threads`(워커 수) · 패널 토글 `view.project` · `project.icons`(OS 아이콘 조회·캐시 · 향상 모드 off) · `project.auto_reveal`(탭마다 펼침 · 기본 off) | **`project.icons`만 등재**(09-23 96차 실측 [26 §7-10](26-performance-architecture.md): 트리 자체는 접속 대비 +0.07 MB · 유휴 CPU 0이지만 **OS 셸 아이콘을 켜면 프로세스에 한 번 +2 MB · GDI +37**(셸 시스템 이미지 리스트 · OS 몫 · 회수 불가) + 워커 스레드·COM 아파트먼트(핸들 ≈ 26 · 스레드 1)는 **조회가 끝난 뒤 유휴 5초에 패널이 거둔다**(`ICON_WORKER_IDLE_MS` · 캐시는 남는다) → 향상 모드 강제 off([45 §4-1](45-perf-boost-benchmark.md)) · 사용자가 끄면 캐시도 비운다) |
| **★ Go to Anything(Ctrl+P) 팔레트**(10-07 T-286 · 12-05 T-559 · [129 §1-4](129-performance-size-build-roadmap.md)) | 전용 스레드 없음 · 열 때 다시 열거가 필요하면(폴더 구성 변경 · 첫 열기 · 감시가 없을 때 TTL `project.index_ttl_secs` 60) `nsql-parwalk` 코디네이터 1 + 워커 `project.scan_threads`(위 행과 같음 · 다 읽으면 끝) | UI 틱마다 결과 수거 4 ms 예산 · 팔레트 덧붙이기 100 ms 간격(덧붙일 때 전량 재채점 = T-559 (c)) · 글자마다 거르기 = 직전 통과 후보만(232ec257 `PassCache`) · 열거 중 혜성 애니메이션 = `ui.max_fps` 간격 다시 그리기(창 전체) | 파일 목록 `goto_files`(PathBuf) + ★ 12-05 준비한 목록(라벨 · 소문자 N개 = 열기 사이에 공유 · c277cac1 · 무효화 = 세대 번호 `goto_gen` · 팔레트가 닫힌 채 `project.goto_cache_secs`(300) 지나면 놓음) · `%` 줄 = 지연 로딩(`goto_lines_pump`) · 아웃라인 = 탭 rev 캐시 | 없음 | 팔레트를 닫으면 원천 해제(파일 목록은 남음 · TTL · 감시로 갱신) | `project.goto_cache_secs`(기본 300 · 0 = 끔 · 12-05) · `project.scan_max`(기본 0 = 무제한) · `project.scan_threads` · `project.index_ttl_secs` · `project.exclude` · `project.watch` · `palette.*` 전용 키 없음 | 미등재 |
| **★ 미리보기 탭**(93차) | 없음 | 없음 | 미리보기 탭은 **한 번에 하나** — 다음 미리보기가 그 자리를 **재사용**(탭·버퍼 새로 만들지 않음) · 편집하면 정식 탭으로 승격 | 파일 읽기 1 | 자리 재사용이 곧 회수 | `project.preview_tab` | 미등재(끄면 탭이 늘어 **메모리가 더 든다**) |
| **★ 파일 다중 열기**(93차) | `multi-open` **1개**(요청당 · 끝나면 종료) | 자리 탭을 먼저 다 만들고 순차 적재 · 창 안 막음 | 파일마다 자리 탭 → 준비본 이동(사본 0) | 파일 ≤ `file.open_max` 10 | 탭 닫힘 | `file.open_max` | 미등재(사용자 동작에만 딸림) |
| **★ WASM 확장 런타임**(98차 · [75](75-extension-sdk-and-dynamic-loading.md)) | 없음(UI 스레드 · 호출마다 새 인스턴스) | 호출 = 인스턴스 생성 + 인터프리트(정책 층 µs~ms) · **페인트 경로에서 부르지 않음** · 설정 변경·명령 때만 | 모듈(검증·컴파일) 확장당 1 · 인스턴스 선형 메모리 ≤ 16 MB(호출 뒤 해제) · 모듈 파일 ≤ 8 MB · 연료 5천만 · 200 ms · 연속 실패 3 = 정지 | 설치 때 GET(파일마다 1회 · 26 §8) · 로드 때 파일 읽기 1 | 삭제 = 내림 · 관리자 끔 = 효과 0 | `extensions.enabled`(관리자) · `extensions.disabled` · (상한은 상수 — 바꿀 일이 생기면 `extensions.wasm_*` 키로) | 미등재(설치·명령에만 딸림 · 앱 크기 +wasmi ≈ 1.2 MiB는 26 §7 인벤토리에) |
| **★ 코드 완성 · 아웃라인**(98차 · [76](76-intellisense-and-outline.md)) | 없음(UI 스레드 · D-202 워커는 예산 실측 뒤) | `.`/2자+250 ms/Ctrl+Space 때만 후보 계산(스냅샷 이진 탐색 O(log n + k) + 랭킹 ≤ `intel.max_items`) · 아웃라인 = 본문 세대가 바뀐 뒤 유휴 틱에 1회(문장 분리 + 낱말 걷기) · 큰 파일 단계(L1+) 끔 | 탭별 `DocCache`(아웃라인 + 문서 단어 ≤ 5,000 · 탭 32개 넘으면 정리) · MRU 20 · 메타는 탐색기 `MetaStore`(64 MB 상한 · 컬럼 LRU) 공유 · 사본 0 | 컬럼 즉시 채움 = 탐색기 메타 세션으로 1건(`Req::ColumnsMeta` · 새 접속 0) | 접속 해제 = `meta.clear()` · `intel.enabled` 끔 = 캐시 비움 | `intel.enabled` · `intel.auto_activation` · `intel.delay_ms` · `intel.max_items` · `intel.popup_rows` · `intel.document_words` · `intel.functions`(정적 표 · 99차) · `intel.budget_ms`(후보 조립이 넘기면 로그 창 한 줄 · D-202 근거) | **`intel.auto_activation` 등재**(향상 모드 = off · 수동 Ctrl+Space만 · 타이핑마다 후보 계산 0) |
| **★ 완성 메타 버킷**(100차 mac · [76 §9](76-intellisense-and-outline.md)) | 없음(탐색기 메타 세션 스레드 재사용) | 접속 직후 현재 스키마·사전 질의 ≤ 8(함수 계열 3 포함 · `intel.from_routines`) · `스키마.` 때 ≤ 7 · 후보 조립은 스냅샷 이진 탐색 그대로 | 메타 저장소 한 벌(탐색기·완성·툴팁 공용 · `meta.cache_mb` 상한 안) · `스키마.` 버킷은 **열린 문서가 그 이름을 안 쓰면 유휴 틱에 즉시 해제**(`reclaim_intel_buckets` · 현재 스키마·사전·트리가 펼친 것은 유지 · 접속 해제 = 전부) | `intel.preload` · `intel.from_routines` | — · 12-29 T-257 = Oracle 사전 요청에 SYS 패키지 이름 질의 하나(같은 요청 · 상한 5,000 · 스위치는 그대로 `intel.preload`) |
| **★ 메모리 모니터**(100차 mac · [80](80-memory-monitor.md)) | 없음(타이머·스레드 0) | 창 닫힘 = 그릴 때 OS 조회 1회/5 s(≈ µs) · 창 열림 = `mem.refresh_ms`(1 s)마다 부품 순회(편집기 탭·결과 탭·서버 칸 · O(1) 어림) + 창 1회 그리기 | `Sample` 1개 · 창 표면(닫으면 해제) · 아이콘 캐시는 `Intel`/탐색기 것을 읽기만 | `mem.statusbar`(끄면 조회 0) · `mem.refresh_ms` · `mem.status_refresh_ms` | — |
| **메모리 창 힙 통계**(10-08 · T-310 · [80 §5](80-memory-monitor.md)) | 없음 | 창 열림 동안 `mem.heap_refresh_ms`(5 s)마다 힙 걷기 1회(결과 10만 행 상태 10~21 ms · 그 밖 매초 표본은 `sys_lite` ≈ 3 ms) | — | — | 창 닫힘 = 0 | `mem.heap_refresh_ms`(1~60 s) | 진단 `NSQL_TRACE_MEMWIN` |
| **루틴 인자 완성 요청**(10-08 · T-317 · [85 §4](85-metadata-layers.md)) | 탐색기 메타 스레드(`Req::Args` · 메타 세션 왕복 1) | 없음(오기 전 "불러오는 중" · 오면 팝업만 갱신) | 루틴별 인자 목록 `ArgState` **한 벌**(L3 · 루틴당 1회 · 오기 전 재요청 없음) | — | L3 회수 규칙 | `intel.enabled`(코드 완성 전체) | 미등재(입력 사건 조건부 · 상시 비용 0) |
| **★ 다중 인스턴스 시작 모드**(93차) | 없음 | 기동 때 1회 `try_lock` | 잠금 파일 핸들 1개를 프로세스가 보유 | `instance.lock`(0 바이트 · 설정 폴더) | 프로세스 종료 | `project.restore_last`(기본 끔 — 둘째 인스턴스가 프로젝트를 복원하지 않는다) | 미등재(비용 0) |
| **★ 토스트 진행 막대**(93차) | 없음 | 수명의 1/100마다(33~250 ms · T-575) | — | — | 카드가 사라지면 0 | `ui.toast_progress` | ✅ `off` |
| **★ IME 안내**(93차) | 없음 | 가린 칸에 포커스가 있는 동안 150 ms마다 조회 2 | — | — | 포커스가 떠나면 0 | `input.ime_hint`(11-01 정합) | 미등재(포커스 조건부라 상시 비용 0 · low 프리셋에서 off) |
| **★ Linux IME 감시**(104차 후반) | 없음 | 가린 칸이 있는 창이 열린 동안 자식 프로세스 1 + 스레드 1(메시지 때만 깨어남) | ~2 MB(dbus-monitor) | — | 창이 닫히면 kill = 0 | `input.ime_hint_watch`(11-01 정합) | ✅ `off` |
| **★ 플래시 메시지**(104차 후반) | 없음 | 유지+페이드(기본 5 s) 동안 그 창 프레임마다 재그리기 | — | — | 끝나면 0 | `ui.flash_hold_ms`·`ui.flash_ms` | ✅ `300`/`200` |
| **확장 패널**(79차) | `ext-index` 1(사용자 동작 때만) + `curl` 자식 | 없음 | 목록 JSON 1벌 | `extensions/` · `index.json` | 패널 닫힘 | `extensions.enabled` | — |
| **탐색기 갱신**(80차) | 메타 스레드(서버별 `nsql-explorer`) | 없음 | 폴더별 디프 갱신(트리 전체 재구축 0) | — | — | `meta.refresh_*` | `meta.refresh_secs=0` · `meta.refresh_highlight_ms=0` |
| **수동 커밋 잠금 방지**(79차) | 없음(메타 세션 1문장) | 없음 | — | — | — | `tx.block_poll_secs` | ✅ `0` |
| **상태줄 git**(33차 · 11-22 C-1 ahead/behind) | `nsql-git` + `git` 자식 3(+ `editor.minimap_git`·거터일 때 `show` 1 = 최대 4) | 없음 | — | 폴더 바뀜·저장·15 s | — | `statusbar.git` | ✅ `off` |
| **북마크**(09-22 · 69) | 스레드 0 · 틱마다 활성 탭의 줄 변경 기록만 소비(O(변경 수)) · 열 때 재탐색 O(줄 수 · `bookmark.relocate_max_lines` 상한) · 저장 = 디바운스 1초/최대 5초 임시 파일 → rename | `bookmark.enabled`(전부 끔) · `bookmark.persist`(저장 끔) · `bookmark.search_lines`/`relocate_max_lines` — 읽는 곳 `bookmarks.rs apply_settings` · 표시 셋 `bookmark.gutter`/`minimap`/`inline_label`(끄면 그 표시 계산 0 · `bm_refresh_tab`) | `bookmarks.rs` `sync_tab`/`tick_save` |
| **그리드 데이터 편집**(09-26 · 87) | 스레드 0(워커 세션에서 적용·재조회) · 변경 집합 = 바뀐 셀만(`ChangeSet`) · 제자리 갱신 = `Arc::make_mut` 세그먼트 1개 복사(공유 시) · 재조회 = 바뀐 행을 `grid.edit_refetch_batch`행씩 묶은 문장(기본 50 · 1 = 행마다 단문 · 11-29) | `grid.edit`(전부 끔) · `grid.edit_refresh`(rows/requery/local) · `grid.edit_refetch_batch`(1~200 · 묶음 크기) · `grid.edit_hidden_keys`/`grid.edit_rowid`/`grid.edit_all_cols` · `grid.paste_max_rows` | 없음 | 적용 뒤 변경 집합 비움 | (편집 중) | 26 §8 두 행 |
| **대량 적재 `nsql import`**(09-26 · 89) | 스레드 0(CLI 주 스레드) · 원료 스트리밍(`DelimReader` 64 KB 버퍼 · 파일 전체 안 듦) · 배치 버퍼 = `bulk.batch_rows` 행 · Oracle 배열 버퍼 2× 배치 | `bulk.batch_rows` · `bulk.commit_every` · `bulk.mode`(single = 최소 메모리) | 없음 | 끝나면 전부 | (CLI) | 26 §8 |
| **텍스트 보기 변환**(29차 · DR-33) | `nsql-textview`(변환 중만) | 없음 | **결과 복제 0**(Arc 공유) · 파생 `text_lines`만 예산에 | — | 보기를 그리드로 되돌리면 | (보기 모드) | — |
| **파일 검색**(T-81 · T-574) | `nsql-search` ≤ `search.threads`(0 = 논리 코어의 절반) · 결과 합치기 = 화면 스레드(한 틱 4 ms 예산 · 탐색기 열거 · 필터 6 ms · [135 §3](135-search-ui-isolation.md)) | 없음 | 파일은 스트리밍 · 결과 줄은 2,000바이트까지 · 결과 개수 ≤ `search.max_matches`(100000 · 넘으면 멈추고 "더 있음" · [모두 바꾸기] 막음 · D-598) | 폴더 걷기 | 검색 끝 | `search.threads` · `search.max_file_kb` · `search.max_matches` | — |
| **신호등**(프로브) | `nsql-probe-collect` ≤ `probe.max_inflight` | 없음 | — | 소켓 SYN | — | `probe.enabled` · `probe.interval` | ✅ 300 s · 동시 1 · ICMP off |
| **미저장 탭 백업 + 프로젝트 자동 저장 — ⑥ 실측**(T-165 P3 · 11-03 · 70 P3-e · [journal 11-03 §9](journal/2026-11-03.md)) | `backup-writer` 1(스냅숏) · 프로젝트 문서 쓰기 = UI 스레드 `std::fs::write`(빠른 저장 창마다 ≤ 1회) | **실측 0** = 2 MB 탭 80자 타이핑 autosave off 65.1 ↔ on 58.5~60.4 ms/frame(편차 안 · 느려지지 않음) · 100탭 열기 = 프로젝트 쓰기 1회 · 종료 2 | 스냅숏 = dirty 탭당 1(`backups/files`) + 프로젝트 파일 v2 블록(미저장 본문 · 2 MB면 2벌 = D-407 설계) | 프로젝트 쓰기 = `autosave_change_ms` 창마다 ≤ 1 · `autosave_secs` 주기 · 종료 2 | 저장·clean 때 스냅숏 삭제 · 종료 join | `project.autosave`(off = 종료 때 묻기) · `project.unsaved_max_mb` | — |

**스레드 원장**(이름 · 언제 생기고 죽나 — D11): `backup-writer`(10-31 28차 · 앱 수명 · 종료 때 남은 쓰기 뒤 join · 작업 없으면 채널 대기) · `nsql-worker`(세션마다 · 세션 수명) · `nsql-sqlite`(SQLite 세션 · 연결 소유) · `nsql-cancel`(실행 취소 요청마다 · 1회) · `nsql-probe-collect`(창이 열려 있는 동안) · `nsql-explorer`(서버별 메타 · 유휴 회수) · `nsql-textview`(변환 중) · `nsql-git`(조회마다) · `nsql-log`(파일 싱크를 켰을 때) · `nsql-search`(검색 중) · `file-load`(큰 파일마다 1회) · `multi-open`(다중 열기 1회) · `ext-index`(확장 목록 1회) · `nsql-demo`(데모 DB 생성 1회). **유휴 상주 = 11~14개**(접속 0이면 11 · 접속 1이면 13~14) — 나머지는 일이 끝나면 죽는다.
**자식 프로세스**: `git`(상태줄) · `curl`(확장 목록) · `ping`(프로브 ICMP · 기본 끔) · `cmd`/`open`/`xdg-open`(OS 연결 프로그램) · `defaults`/`gsettings`(OS 테마) — 전부 **사용자 동작이나 주기 설정에 딸리고**, 끄는 키가 있다. 앱이 상주 자식 프로세스를 두지 않는다(드라이버도 in-process · DR-29).

---

> **부하원 추가(09-16 33차)**: 상태줄 git 조회 스레드 `nsql-git`(git CLI 2회 · 폴더 바뀜/저장/15초 · 동시 1) — 끄는 키 `statusbar.git`.
> **부하원 상한 추가(10-30 182차 · T-121 ②)**: 오프라인 서버 탐색기 메타(서버당 `MetaStore` 64 MB 상한 · 종전 = 전역 상한 없음) — 합계 상한 `meta.cache_mb`(기본 256 · 0 = 없음) · 넘으면 오래 안 쓴 칸부터 컬럼 층 → 전체 비움 · 점검 = 세션 유휴 틱(`session.idle_secs` 0이면 안 돎).
> **부하원 보강(10-30 181차 · T-110 2-3)**: 같은 `nsql-git` 스레드가 `editor.minimap_git` 켬 + 활성 탭이 파일이면 **`git show HEAD:./<파일>` 1회를 더 호출**(같은 주기 · 동시 1 · 본문 = 활성 파일 1개만 메모리) — 끄는 키 `editor.minimap_git` 또는 `statusbar.git`.
> **부하원 보강(11-22 · C-1 ahead/behind)**: 같은 `nsql-git` 조회 한 바퀴에 **`git rev-list --left-right --count HEAD...@{u}` 1회를 더 호출**(같은 주기 · 동시 1 · 추적 브랜치 없음 = 실패 코드 → 표시 생략) — git CLI 2회 → 3회(+ show 1) · 네트워크 0(로컬 추적 ref만 · fetch 없음 · 26 §8 점검) · 끄는 키 = `statusbar.git`(감시는 거터·미니맵 git이 켜져 있으면 계속 · 11-22 git 감시 수정). 대안 = `status --porcelain=v2 --branch` 한 번으로 HEAD·변경 수·ab를 함께(호출 2회로 줄지만 커밋 없는 저장소·detached 표시가 바뀜 → 사용자 결정 후보).
> **부하원 추가(09-16 29차)**: 텍스트 보기 변환 스레드 `nsql-textview`(변환 중에만 · 500행 블록 · 취소 깃발 · **결과 복제 0 — 09-17 DR-33: `ResultData` Arc 세그먼트 공유 + 인덱스 뷰** · 파생 `text_lines`는 예산에 포함) — 끄는 키 없음(보기를 그리드로 두면 0) · 자세히 [journal 29차](journal/2026-09-16.md).
> **부하원 등재(12-08 · T-525 · [132 §11-8](132-table-editor-stage2.md))**: 뷰 이름 변경 계획의 "기대는 객체 수" = **기존 위험 검사 통로에 질의 1 추가**(`tbledit.risk_check` · 운영은 늘 · 스레드 · 상주 0 · PG · SQLite는 질의 0) · SQL Server 파티션 테이블 생성 DDL +1 · MariaDB 시퀀스 목록 = 폴더를 펼칠 때 1(지연) · 원장 = [26 §8](26-performance-architecture.md).
>
> **부하원 등재(12-29 · T-275 D3 · D-612 ②)**: SQL Server DB 전환 보관분 — 떠난 DB 의 `MetaStore`(객체 목록만 · 컬럼 · 상세 · 인자 · 코멘트는 비운 채 = `MetaStore::park`)를 탐색기마다 최근 순으로 보관 · **상한 키 `explorer.db_keep`**(기본 4 · 0 = 보관 없음 = 종전) · 버리는 때 = 접속 해제(`go_offline`) · 트리 초기화(`reset_tree`) · 자격 재결합(`rebind`) · 메모리 압박 정리(`shrink_meta` hard) · 내용을 믿을 수 없을 때(루트를 읽는 중의 전환)는 보관하지 않는다 · 스레드 · 소켓 · 타이머 추가 0 · 합계 상한 `meta.cache_mb` 의 합산식에는 들어 있다(7a64d8d5) — 다만 그 합산은 오프라인 칸만 세므로 접속 중인 칸의 보관분에는 실효가 없다(실제 상한 = 개수 `explorer.db_keep` · 12-30 정정) · 네트워크 = [26 §8](26-performance-architecture.md).
> **부하원 보강(12-29 · T-593)**: 동일 출현 강조의 검색 — 주 선택이 `editor.occurrence_max_chars`(기본 500 · 1~5000) 이하일 때만 · 보이는 행 범위만 · 한 그리기의 출현 상한 2,000 · 같은 화면이면 캐시(다시 찾지 않음) · 끄는 키 `editor.highlight_selection` = off(성능 향상 모드 = off) · 실측 = [journal 12-29 §20](journal/2026-12-29.md)(끄는 중 60~90 µs/그리기 · 병적 문서 0.94 ms).
>
> **부하원 등재(11-28 · T-525 5차 · D-571)**: 테이블 구조 편집기([119](119-table-editor-design.md)) — **자체 스레드 0**(`app/tbledit.rs` · `tbledit_view.rs`에 스레드 생성 없음) · 구조 읽기 · 적용 직전 재확인 · 위험 검사 집계 질의 = 탐색기 메타 세션의 요청 하나(`Req::TableEdit`)에 실어 보냄 · 적용 = 그 서버의 세션으로 문장 하나씩(문지기 `gate_open`) · 메모리 = 열린 탭의 편집 모델 + 되돌리기 단계(탭당 상한 200) — 끄는 키 = **`tbledit.enabled`**(off = 구조 편집 · 새 테이블 명령이 탭을 만들지 않음 · 상태줄 안내) · 줄이는 키 = `tbledit.risk_check`(off = 적용 전 집계 질의 0 · 운영 접속은 늘 검사) · **메모리 원장** = `Cat::TableEdit`(11-29 · 8차 · 묶음 Metadata · 열린 탭의 편집 모델 + 되돌리기 단계 어림 · 실측 = 3컬럼 테이블 탭 하나 969바이트 · 119 §10-11 ⓒ) · **디스크** = 경계가 잡은 내부 오류 때만 `crash/objedit-<시각>.txt` 한 파일(수백 바이트 · 평소 쓰기 0 · 쌓인 파일의 자동 정리는 없다) · **두지 않는 것** = 유휴 회수 `tbledit.idle_secs` · 탭 상한 `tbledit.max_tabs`(개발 판단 11-29 — 미적용 편집이 있는 탭을 유휴로 닫는 것은 위험 · 탭 수는 기존 탭 상한 · 119 §10-3 2). · **2단계 S-2 저장 옵션(12-06 · [132 §11-2](132-table-editor-stage2.md))** = 같은 읽기 묶음(`table_edit_load`)에 질의 +1(`table_options` · MySQL은 `SHOW CREATE TABLE` +1 더) · 새 스레드 · 타이머 · 캐시 0 · 끄는 키 = `tbledit.enabled`. · **S-6 SQLite 재생성(12-06 · [132 §11-7](132-table-editor-stage2.md))** = SQLite 테이블 편집기를 열 때 질의 +2(`sqlite_master` 한 번 = 재생성 원천 · `PRAGMA foreign_key_list` 한 번 = 외래 키 규칙 · 로컬 파일 · 네트워크 0) · 재생성 실행 = 적용 때 한 트랜잭션(테이블 전체를 한 번 복사 = 테이블 크기만큼 디스크 · 시간) · 새 스레드 · 타이머 · 캐시 0 · 끄는 키 = `tbledit.enabled`(읽기) · `tbledit.sqlite_rebuild`(실행 · 기본 off).

## 4. 거버너 — 설정 체계 설계(포트 + 레지스트리 + 설정 선택)

### 4-1. 세 층

```
perf.mode  (auto | full | balanced | low | custom)      ← 마스터 1개 · 상태줄 ⚡ · CLI --perf
   └ 도메인 프리셋(§3 표의 full/balanced/low 열)          ← 레지스트리가 안다(Entry.perf)
        └ 개별 키(§3 표의 키)                            ← 사용자가 직접 바꾸면 그 키만 우선 · 모드 = custom 표시
```

- **`auto`**(기본 후보 · D-58): OS 신호로 고른다 — 배터리 전원 → balanced · 원격 세션(RDP/VNC) → balanced · OS "동작 줄이기" → `ui.animations=off`만 · 그 외 full. **09-16 결정 전까지 기본은 `full`(= 지금 동작 그대로)**.
- **우선순위**: 사용자가 명시한 개별 값 > 모드 프리셋 > 레지스트리 기본. 개별 값을 지우면(설정 창 "기본값으로") 다시 모드를 따른다. 모드를 바꾸면 **개별 값은 남는다**(사용자 의도 보존 · 상태줄은 `custom`으로 알린다).

### 4-2. 레지스트리 — `Entry.perf`

```rust
// nsql-settings
pub struct PerfBinding { pub domain: Domain, pub full: &'static str, pub balanced: &'static str, pub low: &'static str }
pub enum Domain { Db, Net, Cpu, Gfx, Ui, Mem }
pub struct Entry { /* 기존 */ pub perf: Option<PerfBinding> }   // Some = 이 키가 부하원이다(= §3 등재)
```

- `perf: Some(..)`인 키가 **곧 원장**이다 — `nsql config list perf`는 이 키들만 도메인별로 찍는다(§3 표를 손으로 유지하지 않는다 · 문서 표는 "왜"만).
- `Settings::effective(key)` = 개별 값 있으면 그것 · 없으면 `perf.mode`가 custom/full/balanced/low에 따라 `PerfBinding`의 값 · auto면 §4-4 신호로 고른 모드의 값.
- 새 카테고리 `Performance`(Msg::CatPerformance · 사이드바) — 모드 라디오 + 도메인 6그룹(접힘). **기존 키는 카테고리를 옮기지 않는다**(예: `probe.*`는 Connection에 그대로 · Performance 카드에는 링크 행으로 "이 도메인의 키 n개 보기").

### 4-3. 포트 — `nsql_core::Budget`(읽기 전용 스냅샷)

```rust
// nsql-core (의존 0)
#[derive(Clone)] pub struct Budget { pub max_rows: usize, pub fetch_size: usize, pub statement_timeout: Option<Duration>,
    pub probe_inflight: usize, pub connect_concurrent: usize, pub highlight_max_bytes: usize, pub max_occurrences: usize,
    pub max_fps: u32, pub animations: bool, pub caret_blink: bool, pub log_max_lines: usize, pub undo_max: usize, /* … */ }
pub struct BudgetCell(Arc<RwLock<Arc<Budget>>>);   // 워커·스레드가 쥔다 · snapshot()은 Arc clone 1회
```

- UI는 설정이 바뀔 때 `Budget`을 다시 만들어 `BudgetCell`에 **교체**(즉시 반영 · 잠금 짧음). 워커는 **작업 단위마다** `snapshot()`을 읽는다(실행 시작 · 배치 · 프레임). 외부 crate 0.
- nexa-ui 쪽 상한(글리프 캐시 · 페이드 ms · 프레임 간격)은 이미 있는 **전역 세터**(`tokens::set_fade_ms` 류)로 흘린다 — nexa-ui는 설정을 모른다(호스트 몫 · 30 §1).

### 4-4. OS 신호(auto · 안내) — OS 차이는 `nexa-fs`에만(docs/20 규칙)

| 신호 | Windows | macOS | Linux |
|---|---|---|---|
| 배터리 전원 | `GetSystemPowerStatus` | `IOPSCopyPowerSourcesInfo`(objc2 = winit 판) | `/sys/class/power_supply/*/status` |
| 원격 세션 | `GetSystemMetrics(SM_REMOTESESSION)` | 화면 공유 감지 불가 → 없음 | `SSH_CONNECTION`/`WAYLAND_DISPLAY` 부재 |
| 동작 줄이기 | `SystemParametersInfo(SPI_GETCLIENTAREAANIMATION)` | `NSWorkspace.accessibilityDisplayShouldReduceMotion` | GNOME `gtk-enable-animations`(gsettings 읽기 · 실패 = 없음) |
| CPU 코어 수 | `available_parallelism` | 동일 | 동일 |

모듈 = `nexa-fs::sys`(파일 계층이 아니라 이름이 어긋난다 · **D-60**: `nexa-sys` 크레이트로 분리할지). 신호는 **기동 때 1회 + 60초마다**(전원 이벤트 구독은 하지 않는다 · 부하원 등재 · CPU 0에 가까움).

### 4-5. 표시·진단(사용자가 "왜 느린가/왜 꺼졌나"를 본다)

> ✅ 11-21(ca43f383 · T-90 · D-482) = PERF 원장 등재 4 — `db.fetch_size` 200 / 200 / 100 · `probe.dns_cache_secs` 300 / 600 / 3600 · `search.threads` 0 / 0 / 1 · `search.gitignore` on / on / on(full / balanced / low) · `db.statement_timeout`은 **미등재**(사용자 D-482 · D-61 기본 0 유지 = 모드가 실행을 끊지 않게) · `nsql <명령> … --perf <auto|full|balanced|low>` = 그 실행에만(overlay · 저장 안 함) · 도움말(`--timing`이 있는 명령) 등재 · 명령 앞(`nsql --perf low …` · `--perf=low`)과 뒤 모두 허용(1d26b91c · V1 ✓).

- **상태줄 ⚡ 세그먼트**: 모드 이름(`full`이면 숨김 · `custom`은 노란 점) · 클릭 = 모드 팝업(✓ 현재 · Tab Size 팝업과 같은 부품).
- **로그 창 `perf` 종류**: 상한이 실제로 작동한 순간 1줄 — "구문 강조 생략: 2.3 MB > 1 MB(`editor.highlight_max_kb`)" · "페치 200행에서 중단(`grid.max_rows`)" · "프로브 대기: 동시 상한 8". 설정 키를 함께 적어 **한 번에 고칠 수 있게**.
- **`nsql config list perf`** = 도메인별 표(키 · 현재 값 · 출처 = 개별/모드/기본) · `nsql config set perf.mode low` · `nsql --perf low`(1회성).
- **`--trace-net` · `--trace-frames`**(T-90e): 소켓 열기·프레임마다 1줄(stderr 또는 로그 창) — §6 자동 점검의 원천.

---

### 4-6. ★ 실행 속도 향상 `perf.boost`(사용자 09-17) — "UI 구성에만 영향" 키를 최적값으로 **강제 + 잠금**

> **요청 원문 요약**: 성능 항목에 "실행 속도 향상" 메뉴 — 파일/메모리 로딩(I/O) · 아이콘 표시 등 메모리 증가(우클릭 포함) · 렌더링 방식이나 폴링의 시도 횟수·시간 — **실제 동작에는 문제가 없고 UI 구성에만 영향을 미치는 설정**을 모아, 켜면 그 설정들은 수정할 수 없고 설정값과 무관하게 최적값이 적용된다.

**목표(사용자 보충 09-17)**: ① 처음 실행 속도 ② 쿼리 등 네트워크 실행 속도 ③ 백그라운드·편의 기능 스레드 최소화 ④ 메모리 최소화·빠른 회수 ⑤ 체감 속도. 목표 ↔ 항목: ① = 시작 시 로그 창 안 열기 · 아이콘 래스터 0 · git 프로세스 0 ② = 프로브·라이브 로그 폴링 최소(실행 경로의 왕복 수는 그대로 — 결과에 영향이 있는 페치 크기는 제외) ③ = 프로브 스레드 1 · git/감시/자동 갱신 스레드 0 ④ = 아이콘·미니맵·HTML 복사 캐시 0 · 아이콘 캐시 128 · (텍스트 보기 캐시 즉시 해제는 DR-33에서 상시) ⑤ = 애니메이션·페이드·깜빡임·툴팁 0.

**목적 검토(내부)**: `perf.mode`(§4-1)는 *부하를 줄이는* 거버너로 개별 값이 프리셋보다 우선하고(사용자 존중) 동작 상한(행 수·타임아웃)까지 포함한다. 요청은 반대 방향의 **강제 스위치**다 — 개별 값보다 우선하고, 설정 창에서 잠그며, 대상은 **동작 결과에 영향이 0인 키로 한정**한다. 둘은 겹치지 않는다: `perf.boost`는 `perf.mode`와 독립(둘 다 켤 수 있고 강제값이 프리셋보다 위 · custom 표시와 무관). 저장값은 건드리지 않으므로 끄면 그대로 돌아온다. → 우선순위 = **향상 강제값 > 개별 값 > 모드 프리셋 > 기본**([`Settings::effective`]).

**분류(원장 = `nsql-settings::perf::BOOST` · 테스트가 레지스트리 존재·검증 통과를 강제)**

| 구분 | 키 → 강제값 | 사용자 예시와의 대응 | 비고 |
|---|---|---|---|
| 렌더링·애니메이션 | `ui.animations` off · `ui.max_fps` 30 · `editor.caret_blink` off · `ui.fade_fast/slow` 0 · `ui.fade_out_ms` 0 · `ui.slide_ms` 0 · `ui.hover_intent_ms` 120 · `ui.toast_progress` off · **`ui.flash_hold_ms` 300 · `ui.flash_ms` 200 · `input.ime_hint_watch` off**(09-27 · 11-01 정합 이름) | "렌더링 방식" | 다시 그리기 횟수를 줄인다 · `max_fps`·`caret_blink`는 배선 T-90c 뒤 효과 |
| 아이콘·부가 표시 | `explorer.icons` off · `file.os_icons` off · `file.probe_chevrons` off · **`ui.menu_icons` off(우클릭 메뉴 아이콘 · 10-13 = 아이콘 생성·그리기 0 · 칸은 유지해 글 위치 불변)** · `tabs.tooltip` off · `editor.minimap` off · `editor.highlight_selection` off · **`objlink.tooltip` off(10-13 · hover 카드)** · **`ctrl.bookmark_label` off · `ctrl.desc_inline` off(10-13 · 111)** | "아이콘 표시 등 메모리 증가 · 우클릭 포함" | 메뉴 아이콘 = nexa-ctl `set_menu_icons`(토글 도형은 유지) · 툴팁·미니맵·선택어 강조는 추가 반영 |
| 코드 완성(09-24 §187) | `intel.auto_activation` off · `intel.icons` off · `intel.detail_card` off · `intel.document_words` off · `intel.preload` off · `intel.from_routines` off | 팝업은 ⌃Space로만 · 아이콘 래스터·카드 조립·문서 훑기·접속 직후 카탈로그 질의(관계 4 + 함수 3 + 사전 1) 없음 · 수동 완성·시그니처 도움·`intel.match`·상한은 그대로(결과에 닿음) | 72 "코드 완성과 문서 크기" |
| I/O·기동 | `statusbar.git` off(git 프로세스) · `editor.copy_rich` off(복사 시 HTML 생성) · **`ui.clipboard_probe` off(신설 · 우클릭마다 클립보드 읽기 → 붙여넣기 항상 활성)** · `log.open_at_start` off(둘째 창) | "파일/메모리 로딩(I/O) · 우클릭" · 목표 ① | 추가 반영 · `settings.watch_ms`는 만들지 않음(11-21 D-483) |
| 메모리 | `file.icon_cache` 128 | 목표 ④ | 아이콘을 껐으므로 캐시도 최소 |
| 폴링·시도 횟수·시간·스레드 | `probe.interval` 300 · `probe.max_inflight` 1 · `probe.max_retries` 1 · `probe.icmp` off  · `oracle.live.source` off · `oracle.live.interval_ms` 5000 | "Pooling 등의 시도 횟수, 시간" | 신호등은 남기되 드물게 · 라이브 로그는 표시용이라 끔 |

**제외(동작에 영향)**: `grid.max_rows`·`db.fetch_size`·`db.fetch_all_size`·`db.statement_timeout`·`db.cursor_idle_secs`(결과·페치) · `session.*`·`tx.*`(트랜잭션) · `connect.auto_reconnect`·`connect.max_concurrent`·`probe.enabled`(접속·신호등 자체) · `editor.highlight_max_kb`·`editor.max_occurrences`·`editor.undo_max`·`log.max_lines`(기능 상한 — 줄이면 사용자가 잃는다) · `ui.glyph_cache`·`file.icon_cache`(캐시는 클수록 빠름) · `ui.text_gdi/hint/snap/contrast`(글자 품질) · `log.file`(사용자 기능) · `explorer.visible`(사용자 배치).

**구현**: 레지스트리 `perf.boost`(Bool · Performance) · `perf::BOOST` 표 · `Settings::effective` 최우선 · `boost_locked(key)` · `PerfSource::Boost`(`nsql config list perf` 출처 "향상") · 설정 창 = 대상 카드 잠금 + 설명 아래 "⚡ 실행 속도 향상 적용값: X" · 호스트 = 켬/끔 때 대상 키 전부 `apply_setting`(즉시 반영) · 신설 배선 `ui.menu_icons`(nexa-ctl ctxmenu 전역) · `ui.clipboard_probe`(우클릭 클립보드 읽기 생략). 향상 모드는 부하원 원장(§3)에 새 행을 만들지 않는다(기존 키의 값만 강제).

> **09-21 추가 2(사용자 결정)**: 향상 모드 강제 표에 **`grid.result_tabs=off`** — "다중 탭을 끄는 것은 의도적으로 메모리 사용을 억제하기 위한 설정"(목표 ④). 결과 자체는 그대로 조회·표시되고 **동시에 들고 있는 결과의 개수**만 줄어든다(편집기 탭당 하나 · 나머지 즉시 해제 D-73). 다중 탭 설정은 독립 키로 유지하고, 종속 키 `grid.result_tabbar_single`(결과 1개에도 탭 영역)은 그동안 잠긴다. 큰 파일 쪽의 상시 비용은 향상 모드가 아니라 **큰 파일 단계**가 맡는다: 확장 효과 = `file.large_ext_level`(L1) · 구문 강조 = `file.large_syntax_level`(L2) — [59 §5](59-large-file-handling.md).
>
> **09-21 추가(Windows 89차 · 사용자 "추가한 기능 가운데 성능 향상 영역에서 관리할 대상 반영 · OS별 동작 포함")**: 향상 모드 강제 표에 `editor.undo_persist=off`(되돌리기 기록 파일 — 저장·닫기 때 쓰기 + 열 때 읽기·검증 · 세션 안의 되돌리기는 그대로) · `meta.refresh_highlight_ms=0`(갱신 뒤 강조가 사라질 때까지의 다시 그리기). **넣지 않은 것**: `vars.signature_lookup`·`pg.refcursor_expand`(결과가 바뀐다 → 개별 스위치로만 · §3-1) · `vars.persist`(다음 실행의 바인드 값이 달라진다) · `grid.result_per_statement`·`run.cursor_autoshow`·`vars.brace_subst`·`vars.max_value_kb`(결과 표시·값). **OS별**: `gfx.mac_present=iosurface`는 **macOS에서만** 효과가 있는 가장 큰 그리기 지렛대(present 36 → 2.9 ms · 유휴 CPU ⅓)지만 Apple Silicon·크기 조절 중 실기(T-147)와 기본값 결정(D-133)이 끝나지 않았다 — 검증 안 된 경로를 **잠금 강제**하면 문제가 났을 때 향상 모드 전체를 꺼야 하므로 **D-133 뒤 등재 후보**로만 둔다(Windows·Linux는 softbuffer 한 길이라 키가 있어도 효과 없음) · 메모리 회수(`mem.trim_secs`)는 OS별 구현(Windows `HeapCompact` · Linux `malloc_trim` · macOS zone pressure relief)이 이미 목표 ④에 맞아 그대로.
>
> 09-17 추가: 향상 모드 강제 표에 `editor.diff_marks=off`(줄 디프 계산 · 편집마다) · `log.dev_mode=off`(상세 로그 게이트 0 · [48](48-logging-architecture.md)).

**상태줄 ⚡(10-30 · 180차 · T-90)** = 상태줄 블록 `perf`(`define` 뒤 · 순서 편집 창 노출) · `perf.boost` 켜짐일 때만 "⚡" 세그먼트 · 클릭 = 설정 창(성능 분류 = 설정 검색) · 설정 창 Performance 카드 = `CatPerformance` 분류가 이미 담당.

## 5. 시나리오 — 모드가 실제로 바꾸는 것(사용자 관점)

| 상황 | auto가 고르는 모드 | 체감 |
|---|---|---|
| 노트북 배터리 · 카페 Wi-Fi | balanced | 신호등 2분 간격 · 동시 프로브 8 · 30 fps · 강조 512 KB까지 |
| RDP로 사내 서버 접속 | balanced | 애니메이션은 OS 동작 줄이기 따라감 · 프레임 30 |
| 원격 DB가 응답 없음 | (모드 무관) | 실행은 `db.statement_timeout` · Disconnect 즉시 · 탐색기 Loading은 해제로 끊김 |
| 10만 행 조회 시도 | (모드 무관) | 200행에서 멈춤 + 상태줄 "상한" + 로그에 키 안내 |
| 2 MB SQL 스크립트 열기 | full | 1 MB 초과 → 평문 + 로그 안내 · 키 올리면 강조 |
| 저사양 VM(2코어 · 2 GB) | 사용자가 low | 15 fps · 애니메이션 0 · 캐럿 고정 · 프로브 끔 · OS 아이콘 끔 · 로그 1,000줄 |

---

## 6. 상시 점검 — 4층 게이트(사람 손 없이 준수를 증명)

> ★ **12-03 · 게이트의 측정 단계 = `scripts/perf.sh --level quick`(릴리스 게이트) · `--level full`(구조 · 프로필 · 큰 의존 변경 뒤 · 분기)** — 산출 `target/perf/<시각>/summary.txt` 첫 줄 REGRESS 0이 통과 · NOISY는 재실행 · 누수(G-3)는 `mem.leak.open6m_mb_per_cycle` · 129 §3-5.

> ★ **현행 운영(11-01 · 사용자 · D-439 후속)** = 상시 검증은 [102 §5-7](102-collab-session-operation.md)(차수마다 V1·V2 · 워크스페이스 전체 = push 뒤 CI = G-1의 실제 자리) · 아래 게이트 표는 성능 점검([71](71-performance-review-process.md)) 또는 릴리스 게이트를 요청받았을 때만 · G-4 `perf.yml` = 신설 안 함(보류).

> ★ **편집기 페인트 게이트**(55 §5 · "2 MB 본문 페인트 ≤ 20 ms · ↓ 키 ≤ 0.1 ms") = **✅ 11-03 10.2 ms 프레임(editor 6.2)** · 수정 전 57.5/52.3(괄호 표 재스캔 · T-91 · nexa-ui 5169a3f) · 재현 = `target/t91-1103/run.ps1` · [journal 11-03 §11](journal/2026-11-03.md).

| 층 | 무엇 | 언제 | 도구 |
|---|---|---|---|
| **G-1 회귀(단위)** | 상한 경계(페치 200 · 프로브 백오프 · 워커 교체 · 캐시 상한 · 강조 상한) | 매 커밋 `cargo test` | `probe::tests` · `worker::tests` · nexa-ui 캐시 테스트 · (신설) `budget::tests` |
| **G-2 계측(ignored)** | 수치 기준 S-2/S-8/S-10: 워커 5주기 핸들·GDI · 프레임 시간 · 열거 배치 시간 | 릴리스 전 · 부하원 코드 변경 시 | nexa-fs `resource_tests` · 37 §5 벤치 · (신설) `perf_tests` |
| **G-3 실기 자동화** | S-1/S-2 시나리오 표(아래 6-2) — 앱을 띄워 N주기 반복 · 표 출력 · 기준 비교 = exit code | 릴리스 전(Windows 스크립트 · mac/Linux는 T-90e) | `scripts/memcycle.ps1`(확장: 시나리오 인자) · `--trace-net` 카운트 |
| **G-4 CI** | G-1 3-OS · G-2는 Windows 러너에서 `--ignored` 별도 잡(수치는 아티팩트 표) | push · 태그 | `.github/workflows/ci.yml` + `perf.yml`(신설) |

### 6-1. 릴리스 게이트 체크리스트(태그 전에 표로 남긴다 · journal)

1. G-1 green 3-OS · G-2 표 첨부 · G-3 시나리오 6종 표 첨부(증가 0 확인).
2. §2 표의 "지금" 열 갱신 — 미달은 TODO 번호.
3. §3 원장에 이번 릴리스에서 추가된 부하원이 전부 있는가(`nsql config list perf`와 대조 — **차이 0**).
4. [26 §8](26-performance-architecture.md) 네트워크 표와 `--trace-net` 30분 유휴 실측(창 열림/닫힘 두 경우) 일치.
5. 메모리 기준선(26 §7) 재측정 · 착시(Working Set) 아닌 Private로.

### 6-2. 누수 시나리오 표(G-3 · 각 5주기 · 기준 = 2주기 이후 증가 0)

> ★ 11-21 접두 정정(T-281 · D-488 ③): 누수 점검 시나리오 = **`LK-n`**(종전 `L-n` = 라이선스 결정 L-1~L-8과 겹침 · 옛 journal의 `L-n` 누수 표기는 그대로) · [journal 11-21 §23](journal/2026-11-21.md)

| # | 시나리오 | 조작(자동화) | 본다 |
|---|---|---|---|
| LK-1 | 파일 대화상자 열기/닫기 | Ctrl+O → Esc | ✅ 09-15(12주기 평평) |
| LK-2 | 접속/해제 | 접속 창 → Connect → Disconnect | 세션·탐색기 메타 스레드·SID · 워커 교체 뒤 옛 스레드 종료 |
| LK-3 | 실행 반복 | F5 × N(200행) | 결과 셋 교체 · 그리드 캐시 · 타임라인 |
| LK-4 | 탐색기 펼침/접기 | 스키마 3개 펼쳤다 접기 | 노드 벡터 · 아이콘 캐시 |
| LK-5 | 탭 열고 닫기 | Ctrl+T → 입력 → Ctrl+W | `EditState` · undo · 강조 캐시 |
| LK-6 | 설정 창·색 창·단축키 창 열고 닫기 | 메뉴 → Esc | 창 객체 · softbuffer · z_order |
| LK-7 | 파일 열기/저장 | Ctrl+O 선택 → Ctrl+S | 인코딩·줄끝 버퍼 |
| LK-8 | 로그 창 장시간 | 실행 100회 뒤 | `log.max_lines` 상한 작동 |

---

## 7. 구현 순서(T-90) · 결정 대기

| 단계 | 내용 | 크기 |
|---|---|---|
| **T-90a** | ✅ 09-16 49차: 레지스트리 `perf::PERF`(=`Entry::perf()` · 병행 append 충돌 회피로 필드 대신 별도 표 · 필드 이관 후속) + `perf.mode` + `Settings::effective` + `nsql config list perf` + 기존 키 PerfBinding · ~~잔여 = 상태줄 ⚡ · 설정 창 Performance 카드(모드 + 링크 행)~~ → ✅ 10-30 180차(D-405 · 위 "상태줄 ⚡" 절 · Performance 카드 = `CatPerformance` 분류 · 11-01 정합) | 중 |
| **T-90b** | DB: `db.statement_timeout`(드라이버 cancel 포트 — Oracle `OCIBreak` · MSSQL attention · PG `pg_cancel_backend`/소켓 · SQLite `interrupt`) · `db.fetch_size` · 탐색기 숨김 = 세션 안 엶 · ✅ **11-21 확인 = 전부 배선됨**(협업 코드 조사 · TODO T-90 행) | 중 |
| **T-90c** | CPU/GFX: ~~`editor.highlight_max_kb`~~(09-22 폐기) · `editor.max_occurrences`(09-22 배선) · `ui.max_fps` · `ui.animations`(OS 동작 줄이기 = nexa-fs::sys) · `editor.caret_blink` · `file.os_icons` · `file.probe_chevrons` · ✅ **11-21 확인 = 전부 배선됨**(협업 코드 조사 · TODO T-90 행) | 중 |
| **T-90d** | ✅ 09-16 49차: `log.max_lines` · `editor.undo_max` · `ui.glyph_cache` · `file.icon_cache` 세터 + 상한 테스트 + main.rs 배선 | 소 |
| **T-90e** | 진단·게이트: `--trace-net` · `--trace-frames` · 기동 `--timing` · `memcycle.ps1` 시나리오 인자(LK-2~LK-8) · `perf.yml` CI 잡 · 로그 창 `perf` 종류 | 중 |
| **T-90f** | (후보) 더티 영역 다시 그리기 · DNS 캐시 · auto 모드 자동 전환(D-58 뒤) | 대 |

**결정 ✅ 09-16 = DR-31**: D-58 `full` + 1회 안내 · D-59 custom · D-60 `nexa-sys` 크레이트(macOS reduce motion = `CFPreferencesCopyAppValue` · 원격 세션 macOS 없음) · D-61 0.

**(기록) 결정 대기였던 것**
- **D-58** `perf.mode` 기본 = `auto`(배터리/원격 세션이면 balanced) vs `full`(지금 그대로 · 안내만). 권장 **`full` + 상태줄에 "배터리 전원 — balanced 권장" 1회 안내**.
- **D-59** 개별 키를 직접 바꿨을 때 모드 표시 = `custom`(권장) vs 모드 유지·값만 우선.
- **D-60** OS 신호 모듈 위치 — `nexa-fs::sys`(규칙 그대로) vs 새 `nexa-sys` 크레이트(이름이 맞음 · 권장).
- **D-61** `db.statement_timeout` 기본 — 0(없음 · DBeaver 동일 · 권장) vs 60초.

---

## 8. 원장 반영

- [30 §1-2](30-architecture-patterns.md) 체크리스트 **7번 추가**: *"자원(스레드·소켓·디스크·프레임·캐시)을 쓰면 [39 §3](39-resource-governance.md) 부하원으로 등재하고 설정 키(`Entry.perf`)를 붙였는가 · §2 기준 어느 행에 걸리는가."*
- [26 §8](26-performance-architecture.md) 표는 그대로 · 머리에 "상위 원장 = 39 §3-2" 한 줄.
- [24 설정 체계](24-settings-and-vscode-analysis.md): 카테고리에 Performance 추가(T-90a 때).
- CLAUDE.md §3 작업 규약에 한 줄: **부하원 등재 규칙**(네트워크 규칙과 나란히).
