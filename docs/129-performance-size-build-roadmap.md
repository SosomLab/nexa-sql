# 129 — 성능 · 메모리 · 크기 · 빌드 구조 로드맵 + 정규 측정 흐름

> 📐 **초안(12-03 · 협업 작성 · 개발 결론 초안이 뼈대)** — 사용자 12-03 지시 둘: ① "전체 실행 속도를 각 구간별로 측정하고 메모리 사용량 역시 구간별로 측정 · 속도 향상 및 메모리 사용량 절감이 가능한 기법/기술을 연구 · 실행 파일의 용량을 줄이고 필요하면 분리하는 방법을 연구 · 수정 시 컴파일되는 크레이트가 큰 경우를 고려해 소스 모듈화를 통해 빠른 빌드 및 배포가 가능하도록 전반적인 구조 변경에 대해 깊은 연구" ② "이번 측정/연구/설계는 향후에도 계속 사용할 내용이고 정규화된 검증 방법을 통해 지속적으로 시도/관리 · 결론이 정리되면 기존 문서 및 기법들과 함께 최신화하고 지속적으로 관리".
> 근거 = 1단계 조사(협업 · 읽기 전용 · 하위 에이전트 3) · 2단계 실측(협업 · 12-03 01:13~02:05 · HEAD 7ee16fa8 · macOS Intel i9-9980HK · Retina 3072×1920 · Release lite x86_64 · 원 로그 `target/perf/stage2-20261203-0113/`) · `scripts/perf.sh` 첫 실행(개발 · 12-03 02시대) · 크기 · 빌드 변형 측정(개발 · 12-03 03:00~04:03 · HEAD a2321804 · `target/perf/variants.sh` 미커밋 · 변형마다 `perf.sh --level quick --runs 10 --lite-dir` · 원자료 `target/perf/variants-result.tsv` · `target/perf/var-<이름>/summary.txt`) · 코드 읽기 · [journal 12-03 §3 · §5](journal/2026-12-03.md).
> 표기: **[실측]** = 이번에 잰 값 · **[기록]** = 앞선 문서의 값(날짜 · 판 · OS 함께) · **[추정]** = 재지 않은 판단(착수 전에 잰다).
> 원칙: 조각마다 **지표 키 · 지금 값 · 목표 값**을 먼저 적고 `scripts/perf.sh`로 전후를 잰다. 재지 않은 "빨라질 것"은 계획에 넣지 않는다. 이 문서가 **수치의 원장**이다 — 다른 문서(26 · 39 · 45 · 71 · 80 · 93 · 120 · 30)는 자기 절에서 여기로 링크한다.

## 0. 한 장 요약

| 축 | 지금 [실측] | 가장 큰 몫 | 먼저 할 일 |
|---|---|---|---|
| 기동(mac) | `main` → 창 보임 380 ms · 첫 페인트 끝 465 ms(누적 · 예산 S-14 300 ms) | 앱 조립 ≈160 ms(그중 글꼴 28~35 · 이벤트 루프 생성 ≈85) · **창 생성(`resumed` 안) ≈220 ms** · 첫 페인트 ≈85 ms | R1 `resumed` 구간 계측 + 빈 창 바닥 |
| 프레임(2 MB 타이핑) | 평균 16.8~17.9 ms(게이트 20) · 편집기 몫 9.0~10.1 ms | Retina 화소 수 [추정] | R7 부분 다시 그리기(T-198) |
| 메모리 | 접속 유휴 35.9 MB(창 1400×900 고정 · perf.sh) · 10만 행 정점 133 → 안정 75.5 MB(창 고정 전 값) | **창 표면**(정점 79.3 · 유휴 ≈19~20 MB) > 결과 데이터 21.3 MB | R4 표면 풀 상한 · 가려진 창 회수 |
| 실행 파일 | GUI 28,270,632 B · CLI 13,376,224 B(mac x86_64 lite) | nexa_sql 6.4 MiB · std 3.2 · TLS ≈2.1 · 내보내기 형식 ≈2.1 · WASM ≈1.2 | ✅ R3 **중간안 적용됨(c6caf36e · D-578 · 12-03 밤)** = 뜨거운 길만 3 · 나머지 s → GUI 24,364,936 B(−13.8 %) · CLI 10,343,736 B(−22.7 %) · 시간 REGRESS 0(§4-2-c) · R2 `wat` 끄기(실측 GUI −605 KB) · 전역 s(−26 %)는 full에서도 CPU 구간 +8~12 % → 보류 카드 · 크기 손잡이는 메모리 영향 없음(§4-2-a) |
| 빌드 | 편집 한 주기 ≈30 s = 증분 빌드 7~15 s + 시험 빌드 ≈9 s + clippy ≈11 s(perf.sh full · 예열 뒤 · **본문 편집**) · **문구(`Msg`) 추가 · 삭제 = 증분 31.3 s(주석 9.1 s의 3.4배 · 한 주기 ≈+22 s)** · 깨끗한 Debug 4분 25초 · 링크 2 % | bin 20.5만 줄의 분석 + 코드 생성 · 문구 추가 때 = bin 재컴파일이 몸통(열거형 꼴 변화 → `Msg`를 쓰는 본체 함수 전부 증분 캐시 무효) | 본문 편집 기준으로는 크레이트 분리 · 표 생성 근거 없음(R5 보류) · 문구 추가 주기 대책은 [미측정](§5-2 판단 5) · Release = 깨끗한 fat 546 s 중 **본체 codegen + LTO ≈77 %**(재빌드 419 s) · thin LTO는 배포 기각 · 로컬 측정용 빠른 프로필 후보(239 s) · 남는 손잡이 = CI 소요 · 깨끗한 빌드 꼬리 |

## 1. 실행 속도 — 구간별

### 1-1. 기동(mac · 10회 · [실측])

`[startup]` 표식(누적 ms · `main` 기준 · main.rs:1741 `boot`)과 `[startup:resumed]` · `[frames] … first paint … at +N ms`(같은 `boot` 기준 누적).

| 구간 | 누적 ms | 구간 ms | 비고 |
|---|---|---|---|
| 프로세스 → `main` | — | — | 바깥 시계(첫 stderr) 194 ms = dyld · 정적 초기화 포함 참고치 |
| 설정 읽기 | 0 | 0 | |
| 글꼴 | 28~35 | 28~35 | [기록] 11-01 109~171 → −75 %(지연 로딩) |
| 이벤트 루프 생성 | 109~125 | ≈85 | winit `EventLoop::new` = AppKit 초기화(앱 코드 밖) |
| 앱 조립 끝(`app`) | 152~169 | ≈40 | 테마 · 워커 · 프로필 · 창 부품 |
| 창이 보임(app-win) | 380(중앙값 · 범위 373~433) | **≈220** | ★ 계측 빈 곳 — `resumed` 안(창 생성 · 표면 · 메뉴 · 첫 레이아웃) |
| 첫 페인트 끝(paint) | 465(중앙값) | **≈85** | 첫 프레임 그리기 자체 ≈61 ms(`first paint 60.72ms`) |

- [기록] 11-01 mac = app-win 396~419 · paint 472~481(같은 `boot` 기준 누적) → 이번과 큰 차이 없음. 앱 조립은 221~288 → 152~169로 빨라졌으나 창 · 페인트 구간이 그대로다.
- [기록] Windows 창까지 53 ms(11-03) · Linux 42 ms(11-28) — 차이는 **AppKit 쪽**으로 [추정](앱 조립은 세 OS 비슷).
- ⚠ 같은 판이 기계 상태에 따라 app-win 378 ↔ 534~553 ms(paint 616~655)로 통째로 움직였다(perf.sh · 사용자 앱이 떠 있는 기계 · 원인 미확정) → 판정 지표 = **가장 빠른 실행(`*_min_ms`)** · 중앙값은 참고 · **기준선 = 12-03 02시대 기계 상태(눈금 `env.calib_cpu_us` 61,050 µs)와 함께 읽는다** — 02:05의 378 ms 판은 눈금을 재기 전이라 직접 비교 불가(§3-3).
- 손잡이:
  1. **R1 계측부터** — `resumed`의 단계 표식을 perf.sh가 구간(`start.phase.*`)으로 읽게 하고, 빈 winit 창 하나만 띄우는 기준 프로그램(= 이 OS의 바닥)과 견준다. 바닥이 ≈200 ms면 mac 예산(S-14)을 OS별로 다시 정한다(사용자 결정 · DR-17 · 39 §6).
  2. 첫 페인트 전에 없어도 되는 것(탐색기 · 결과 그리드 · 미니맵 · 상태줄 세그먼트)의 초기화 · 래스터를 첫 프레임 뒤 유휴로(61 §1-8 지연 로딩) [추정].
  3. 로그인 화면이 접속 화면보다 큰 몫(창 고정 66.1 vs 35.9 MB) = 로그인 창과 주 창 표면이 함께 살아 있는 것으로 [추정] → R4.

### 1-2. 조회(10만 행 × 5열 · SQLite)

- CLI wall 682.7 ms(중앙값 · 같은 날 perf.sh min 572 ms) · 앱 안 `--timing` = connect 2.2 · execute 0.13 · **fetch 88.9 ms(21.3 MB · 행 생성 포함)** · 합 89 ms [실측]. → 나머지 ≈590 ms는 SQLite 실행이 아니라 **프로세스 기동 · 결과 글 만들기(grid 형식 · stdout = /dev/null) · 종료**다(render 단계가 `--timing`에 찍히지 않음 = 계측 빈 곳).
- GUI 첫 페인트 프레임 최대 53.5 ms([기록] 11-01) · 이번 전수 s7 프레임 평균 18.4 · 최대 78.0 ms(grid 2.9 · chrome 4.6 · top 3.4) [실측].
- 계측 빈 곳 = CLI render · Compose · Receive · Navigate · Cleanup(26 §) · Oracle 외 접속 구간 → Timeline에 단계 추가(각 층은 자기 단계만).

### 1-3. 편집기

- 2 MB 끝에 150회 붙이기 · 헤드리스: 프레임 평균 16.8~17.9 ms · 편집기 9.0~10.1 · chrome 2.7~2.9 · present 2.3 ms [실측] · [기록] Windows 11-03 10.2(편집기 6.24).
- 원인 [추정] = Retina 화소 수 → **R7 부분 다시 그리기**(T-198 ⏸): 글자 하나 입력 = 그 줄(과 캐럿 줄)만 래스터 + 그 사각형만 present. 기대 = 편집기 몫 9 → 3 ms [추정].
- 값 창 32 MB 한 줄 = 열기 7.14 s · RSS +322 MB([기록] Linux 11-29) → **R10** 접두 폭 캐시를 띠 단위(예: 64 KB) · 필요할 때만. 목표 = 1 s 이하 · 추가 메모리 ≤ 파일 크기 0.5배.
- 70만 줄 첫 그리기 1,328 ms([기록] Windows 11-03) → 줄 폭 최댓값 계산을 보이는 구간 + 유휴 분할로 [추정].
- 65 MB 파일: `[load] fill` 0.0 ms(UI 스레드 몫 없음) · 2 MB 3.9 ms [실측].

## 2. 메모리 — 구간별(footprint MB · 판정은 footprint · RSS는 참고)

| 시점 | 합계 | 창 표면 | 결과 데이터 | 비고 |
|---|---|---|---|---|
| 로그인 유휴 | 86.6 → **66.1**(창 고정) | — | 0 | [실측] 창 크기 미고정 → perf.sh 1400×900 고정 |
| 접속 유휴 | 56.1 → **35.9**(창 고정) | 19.8 → 19.2 | 0 | [기록] 11-01 25.6 · 남는 차이 ≈+10 MB = 원인 미상 [추정] |
| 10만 행 직후(정점 · +6.5 s) | 132.8~134.7 | **79.3** | 21.3 | [실측] 창 미고정 · 3회 |
| 10만 행 안정(전수 s7 +13 s) | 75.5 | (미분해) | 21.3 | [실측] |
| 결과 탭 닫은 뒤 | 56.6~59.9 | 19.8 | 0 | 표면 해제 시점에 따라 38 ↔ 79 MB로 흔들림(perf.sh) → info |
| `mem.trim` 뒤 | 56.6~57.1 | 19.8 | 0 | |
| 65 MB 파일 직후(+2 s) | 221.6 | 79.3 | 본문 72.9 | 일시 버퍼(디코드 사본) [추정] |
| 65 MB 파일 +20 s | 162.0 | 19.8 | 본문 72.9 | 본문 = 파일×1.12(적정) |
| 큰 파일(창 고정 · perf.sh full) | 6 MB 44.6 · 20 MB 58.7 · 65 MB **112.7** | — | — | `mem.open{6m,20m,65m}_foot_mb` [실측] |

- **가장 큰 변동 몫은 데이터가 아니라 창 표면**이다 — 화면이 크게 바뀌는 순간 4장(79.3 MB)까지 늘었다가 몇 초 뒤 1장으로 돌아온다(IOSurface 유휴 해제 · D-133).
  - R4 ① 표면 풀 상한(2장) + 유휴 해제 앞당기기 → 정점 −40 MB [추정] ② 가려진 · 닫힌 창(로그인 · 보조 창)의 표면 즉시 회수 → 로그인 66 → 45 이하 [추정] ③ 부분 present(R7)면 전체 표면 교체가 줄어 풀이 덜 부푼다.
- **결과 데이터 = 셀당 ≈45 B**(22,377,790 B ÷ 50만 셀 [실측] · [기록] 셀당 32 B + 힙 문자열 · 26:87) → R9 세그먼트 안 열 지향(T-102 · D-486 보류): 숫자 열 8 B 고정 · 글 열 = 오프셋 4 B + 연속 바이트. 기대 = 절반 [추정] · 측정 조각 먼저(세그먼트 하나를 두 방식으로 채워 `mem.rows100k.settled.resultdata_mb` 비교).
- 누수: 6 MB 열기 · 닫기 ×8 = 2단계 기울기 0.025 MB/주기(창 미고정) · perf.sh full **0.275 MB/주기**(footprint 35.8 → 37.0 · 창 고정) [실측] — 두 값이 다르다 = **지켜볼 값**(기준선 허용 ±200 % · 다음 full에서 추세 확인).
- RSS는 닫은 뒤에도 +30 MB 남지만 footprint는 회수 = 재사용 가능 페이지 [추정] → **판정 = footprint**.

## 3. 정규 측정 흐름 — `scripts/perf.sh`

### 3-1. 사용

```
scripts/perf.sh --level quick     # 크기 · 기동 · 2 MB 열기 · 10만 행(조회 구간 + 메모리) · CLI wall
scripts/perf.sh --level full      # quick + 큰 파일(6 · 20 · 65 MB) · 누수 주기 · 빌드 시간(증분 · 시험 · clippy)
옵션: --no-build · --only <단계,…> · --update-baseline · --runs <N> · --out <폴더> · --lite-dir <폴더>(프로필 변형 비교) · --force
```

- **단계**: release(Release lite + 같은 빌드의 SQLite cdylib · `target/lite`) → drivers(`scripts/lite-dev-drivers.sh`로 `NSQL_DRIVER_DIR` = 내려받기 없음) → prep(격리 `NSQL_HOME` = OS 임시 `nsql-perf-*` · **창 크기 고정 `window.main_size=1400,900`**) → size → startup → scenario → memory → cli → build(full만).
- **원칙**: 측정 대상 = 배포하는 판(Release lite · D-363) · `target/release`를 건드리지 않는다 · 입력 주입 0 · `NSQL_NO_ACTIVATE=1` · 실패해도 끝까지 · 다른 cargo/rustc가 돌면 시작 거부(`--force` = 결과에 표시) · 실서버 수치는 재지 않는다(네트워크 변동 · 익명화 — 필요하면 기존 `*-perf-all`을 env와 따로) · 끝나면 격리 홈 삭제(시험 자료 `target/perf/data`는 재사용).
- **산출**: `target/perf/<시각>/summary.txt`(첫 줄 = `REGRESS n · BETTER n · PASS n · NOISY n · NOBASE n · MISSING n`) + `metrics.tsv`(키 · 값 · 단위 · 반복 수 · 폭) + 원 로그 · 이력 `target/perf/history.tsv` · 종료 코드 = REGRESS 수(+ 실패 단계 수).

### 3-2. 기준선

- `perf/baseline-<os>.tsv`(저장소 · 지금 macOS만) — 칸 = 키 · 값 · 단위 · 허용(%) · 방향(`lower` · `higher` · `info`) · 판 · 커밋 · 날짜.
- 허용 편차 기본(perf.sh `tol_of`) = 크기(bytes) 2 % · 메모리(MB) 10 % · 빌드(s) 25 % · 개수 0 · 그 밖(시간 ms) 15 % — **제안값**, 기준선 3회 측정의 흔들림을 보고 지표별로 조정(§6 R0).
- **갱신 = `--update-baseline`만 · 사용자 확인 뒤 · 커밋 메시지에 사유**(기준선을 올리는 것 = 후퇴 승인).
- 첫 기준선 = `perf/baseline-macos.tsv`(지표 79 · full · 12-03 mac Intel · Release lite · 창 1400×900 · 커밋 29a61545) — 1회 측정값이라 허용 편차는 3회 측정 뒤 조정.

### 3-3. 흔들림 규칙(실측으로 정한 것)

1. **창 크기 고정**: 창 크기가 표면 메모리를 정한다 — 고정 전 접속 유휴 56.1 MB → 고정(1400×900) 35.9 MB. 11-01 대비 "2.2~2.5배"의 대부분은 창 크기 차이였다(후퇴 아님).
2. **시간 판정 = 가장 빠른 실행(min)** · 중앙값은 `info` — 같은 판이 기계 상태로 기동 378 ↔ 534~553 ms · CLI 572 ↔ 682 ms로 통째로 움직였다.
3. **눈금(`env.calib_cpu_us`)**: 고정 연산의 최소 소요를 시작과 끝에 재어 작은 쪽 · 기준선과 ±10 % 넘게 다르면 시간 지표의 REGRESS · BETTER를 **`NOISY`로 내린다**(크기 · 메모리 판정은 그대로).
4. **메모리 정점과 안정을 나눈다**: 동작 직후(정점) · +10 s(안정) · 닫은 뒤 · `mem.trim` 뒤 — 닫은 직후는 표면 해제 시점에 따라 38 ↔ 79 MB로 흔들려 `info`, 판정은 `settled` · `trimmed`.
5. **빌드 증분**: 파일 내용은 바꾸지 않는다(`touch` = mtime만 · 소스 소유 규칙) → 값은 **하한**. 시험 빌드 · clippy는 첫 호출을 예열로 버리고 둘째 값을 적는다(첫 호출 = 그 구성의 차가운 빌드).
6. 실기 Debug 인스턴스 · 다른 빌드 · 무거운 사용자 앱이 돌면 시간 값이 흔들린다 → 작업판으로 확인하고 측정 동안 끈다(내가 띄운 것 · `target/debug` exe만).
7. **메모리 지표도 화면 상태에 따라 흔들린다(12-03 저녁 [실측] · 남은 과제)**: 같은 판을 세 번 재니 `mem.open2m_foot_mb` 84.2 → 109.6 → 36.1(기준 47.7) · `open65m` 171.3 → 112.7 → 102.5 · `open6m` 44.0 → 33.6 → 33.5 · `rows100k.peak` 91.5 → 116.4 → 53.9 MB. 차이가 창 표면 한 장(19.2 MB)의 배수 꼴 → 표면 할당 시점 · 화면 상태(잠금 · 화면 꺼짐 · 다른 Space로 [추정] — 미확인)에 달린 것으로 본다. 밤(03~05시)에는 ±1 %로 안정했다. → **기준선의 시간 · 메모리는 조용하고 화면 상태가 고정된 때만 뜬다** · 보완 후보(미구현) = perf.sh가 표면 수를 함께 적어 판정에서 걸러 내기.

- **편집 탐침 되돌리기 주의**(12-03 · 개발): 탐침을 `cp -p`로 되돌리면 mtime이 옛 값이라 cargo가 "안 바뀜"으로 본다 → 꼴을 바꾼 탐침은 `cat`으로 되돌리고 한 번 더 빌드한다(perf.sh에 반영됨 · b74b799f).

### 3-4. 지표 키 원장(metrics.tsv 첫 칸 = 기준선 키)

| 묶음 | 키 | 단위 · 방향 |
|---|---|---|
| 크기 | `size.{gui,cli}_bytes` · `size.{gui,cli}.{text,const,unwind}_bytes` | bytes · lower |
| 기동 | `start.{login,conn}.{appwin,paint,cpu3s}_min_ms`(판정) · 같은 이름 `_med_ms` · `…window_*`(info) · `start.phase.<표식>_ms` | ms · lower / info |
| 메모리 유휴 | `mem.{login,conn}.idle_foot_mb` | MB · lower |
| 메모리 10만 행 | `mem.rows100k.{before,peak,settled,closed,trimmed}_mb` · `….surfaces_mb` · `….resultdata_mb` | MB · lower(closed = info) |
| 메모리 파일 | `mem.open{2m,6m,20m,65m}_foot_mb` | MB · lower |
| 열기 | `open.*.fill_ms` · `open.stall_count` | ms · count |
| 조회 | `query.100k.{fetch,total,frame_max}_ms` | ms · lower |
| CLI | `cli.sqlite.{100k,200}_wall_min_ms` · `cli.version_wall_min_ms` | ms · lower |
| 누수 | `mem.leak.open6m_mb_per_cycle` | MB/cycle · lower |
| 빌드(full) | `build.incr.{bin_leaf,i18n,settings,core,nexa_ctl}_s` · `build.edit.{bin_leaf,i18n,i18n_add}_s` · `build.{test_norun,clippy_tests}_s` | s · lower · `i18n_add` = b74b799f 추가 · 기준선 없음(NOBASE · 갱신 = 사용자 확인 뒤) |
| 환경 | `env.display_retina` · `env.load1_x100` · `env.calib_cpu_us` | info |

### 3-5. 언제 다시 재는가

| 때 | 수준 |
|---|---|
| 릴리스 게이트(verify full 다음) | quick |
| 크레이트 경계 · `[profile.*]` · 큰 의존 추가 · 렌더러/그리드/편집기 핵심 변경 뒤 · 이 문서 로드맵 조각(R*) 전후 | full |
| 분기(3개월)마다 · 새 OS / 툴체인 판 | full(기준선 묵음 해소) |
| CI 매 릴리스 | size(자산 크기 · 기준선 대조 · 경고만 — 남은 일) |

### 3-6. 묵은 수치 규칙

- 수치는 **값 · 단위 · 판 · OS · 커밋 · 날짜**를 한 줄에.
- 기준선 날짜가 90일 넘거나 그 영역에 큰 변경(위 full 조건)이 있었으면 `묵음` → 다음 full에서 갱신 후보.
- 문서 본문의 옛 수치는 지우지 않고 `(종전 · <날짜>)`로 내려 두고 새 값을 위에.

## 4. 실행 파일 크기와 분리

### 4-1. 분해([실측] mac x86_64 lite)

섹션(`size -m`): GUI 28,270,632 B = `__text` 22,601,297(80 %) · `__const` 3,496,744(12 %) · `__gcc_except_tab` 569,768 + `__eh_frame` 379,432 = **unwind 표 0.95 MB(3.4 %)** · `__cstring` 245,196 · `__DATA,__const` 681,376 / CLI 13,376,224 B.

크레이트(cargo-bloat `--crates` · `.text` MiB · 도구 = `target/tools/bin/cargo-bloat` 프로젝트 안 설치):

| 묶음 | GUI | CLI | 성격 |
|---|---|---|---|
| 본체(`nexa_sql` / `nsql`) | 6.4(29.9 %) | 0.56 | 자기 코드 · `opt-level=3` |
| std | 3.2 | 1.3 | 단형화 |
| TLS(`aws_lc_sys` 1.7 + `rustls` 0.37) | ≈2.1 | ≈2.1(`.text`의 ≈21 %) | lite에서 쓰는 곳 = 내려받기 · 라이선스로 [추정] — 확인 필요 |
| 내보내기 형식(`parquet` 1.1 · `rust_xlsxwriter` 0.59 · `calamine` 0.23 · `zip` 0.14) | ≈2.1 | ≈2.1 | 가끔 쓰는 기능 |
| WASM(`wast` 0.48 · `wasmi` 0.37 · `wasmparser` 0.36) | ≈1.2 | — | `wast` = 글 형식(.wat) 파서 |
| `nexa_ctl` 0.71 · `nsql_script` 0.52 · `nsql_catalog` 0.44 · `regex_automata` 0.37 · `rustybuzz` 0.26 | | | rustybuzz = D-394(코드 상주) |

- [기록] v0.10.2 → v0.11.0 설치본 +10.3~16.0 %(unwind D-567 + 구조 편집기 · 몫은 가르지 못함) · v0.11.1 +0.04~0.12 %.
- [기록] Linux unwind GUI 31.99 MB(11-28) > DR-17 "바이너리 ≤ 30 MB" — strip 여부 미확인 → 같은 HEAD로 Linux 재측(§6 남은 일).
- mac에서 unwind 표 자체는 0.95 MB — Linux 증가분 2.64 MB와의 차이는 착지 패드 코드 몫으로 [추정].

### 4-2. 손잡이(효과 큰 순 · S1 · S2 = [실측 12-03 변형 측정 · §4-2-a] · 나머지 [추정])

| # | 손잡이 | 기대 | 위험 · 걸림돌 | 번복되는 결정 |
|---|---|---|---|---|
| S1 | wasmi `wat` 피처 끄기(wasmi 기본 기능 끔 · std만) | **GUI −605 KB(−2.1 %) · CLI 0 [실측]**(추정 −0.5 MB) | 기능 영향 = .wat 글 형식 플러그인 로드 불가(바이너리 .wasm만) · 속도 BETTER 1 · PASS 19 | D-336a(보류 → 실행) |
| S2 ✅ | **적용됨(c6caf36e · D-578 · §4-2-c)** = 중간안 mid-s(뜨거운 길만 3 · 나머지 s · 변형 측정 = §4-2-b) · 앞선 후보 cold-s(차가운 의존 31개만 s · §4-2-a)를 대체 | **GUI −3.95 MB(−14.0 %) · CLI −3.10 MB(−23.2 %) [실측 · strip 뒤 값]**(cold-s −1.60 · −1.12 MB · 착수 전 추정 −3~5 MB) | full 수준 속도 = 대조군 두 번의 흔들림 안 · REGRESS 0 · 적용 조각에서 Cargo.toml 정식 프로필 + strip 확인 + full · 71 A~G 다시 재기 | D-332 |
| S3 | TLS 공급자 aws-lc-rs → ring | −1.2 MB [추정] · 깨끗한 빌드에서 aws-lc 빌드 스크립트 153 s 제거(ring도 C/asm 빌드가 있어 순감은 그보다 작음 [추정]) | 드라이버 확장과 같은 스택(D-348) · 알고리즘 범위 · lite에서 TLS를 실제로 쓰는 곳 확인이 먼저 | D-348 · D-331 |
| S4 | 내보내기 형식을 확장으로 분리(드라이버와 같은 장치 = 서명 cdylib · 자동 설치 · 따로 버전) | GUI −2.1 · CLI −2.1 MB | 첫 내보내기 때 내려받기(오프라인 번들) · ABI 한 벌 추가 | DR-3 예외 원장(D-432) |
| S5 | DBMS 아이콘(PNG 694장 1.6 MB · build.rs:35)을 묶음 파일로 · 기본은 대표 세트만 | −1.5 MB | 런타임 자원 경로 해석 함수 없음 · 설치 누락 폴백 | D-330 |
| S6 | mac Universal 대신 아키텍처별 dmg | 내려받기 ≈−50 % [추정] | Homebrew cask · 내려받기 분기 | 33(배포 형식) |
| — | CLI/GUI 공용 동적 라이브러리 | 합계 −5~7 MB | Rust ABI · LTO 경계 상실 · 기동 지연 | DR-27 · 33:30 = **권하지 않음** |
| — | UPX · encoding_rs 제거 · unwind 되돌리기 | — | 이미 기각 · unwind는 D-329 오류 경계 | — |

S1~S5 합 = GUI 28.3 → ≈17~18 MB [S1 · S2(mid-s) 실측 + S3~S5 추정 · −36~40 % · 손잡이끼리 겹침(예: mid-s가 wasmi · TLS를 이미 줄임)은 재지 않아 합은 상한 쪽 추정](12-03 초안 ≈18~19 → cold-s 기준 ≈19.5~20.5 → mid-s 기준으로 다시 고침).

#### 4-2-a. 크기 · 빌드 변형 측정 [실측](12-03 03:00~04:03 · macOS Intel · Release lite · HEAD a2321804 · 개발)

방법 = `target/perf/variants.sh`(미커밋 · `target/var`에 빌드) → 변형마다 `perf.sh --level quick --runs 10 --lite-dir`. 눈금 전부 ×0.96~1.01(NOISY 0).

| 변형 | 설정 | 빌드 s | GUI B | CLI B | GUI 변화 | CLI 변화 | 판정(기준선 대조) |
|---|---|---|---|---|---|---|---|
| base | 현행(fat LTO · opt 3) · 깨끗한 폴더 | 546 | 28,270,640 | 13,376,232 | — | — | (대조군) |
| base-relink | main.rs touch 뒤 재빌드 | 419 | 같음 | 같음 | 0 | 0 | PASS 20 |
| wat-off | wasmi 기본 기능 끔(std만) | 444 | 27,665,896 | 13,376,232 | −2.1 %(−605 KB) | 0 | BETTER 1 · PASS 19 |
| cold-s | 차가운 의존 31개만 opt-level "s" | 502 | 26,672,448 | 12,253,928 | −5.7 %(−1.60 MB) | −8.4 %(−1.12 MB) | REGRESS 0 |
| bin-s | cold-s + nexa-sql · nsql-cli 본체 s | 343 | 27,312,832 | 13,144,224 | −3.4 % | −1.7 % | REGRESS 0 |
| all-s | 전역 opt-level "s" | 411 | 21,001,232 | 9,425,512 | −25.7 %(−7.27 MB) | −29.5 %(−3.95 MB) | REGRESS 0(quick) |
| thin | lto "thin" + codegen-units 16 | 239 | 32,552,176 | 15,485,184 | +15.1 % | +15.8 % | REGRESS 2(크기뿐) |

cold-s 목록(31개 · `variants.sh` `COLD` 원문 — 개발 회신의 "32개"는 셈 착오) = parquet · rust_xlsxwriter · calamine · zip · wast · wasmparser · wasmi · wasmi_core · wasmi_ir · wasmi_collections · regex-automata · regex-syntax · fancy-regex · nsql-catalog · nsql-ddl · nsql-i18n · nsql-settings · nsql-format · nsql-io · nsql-license · rustls · rustls-webpki · quick-xml · brotli · flate2 · snap · lz4_flex · thrift · paste · num-bigint · chrono.

해석:
1. **속도 비교는 기준선이 아니라 같은 밤 대조군 base-relink와** 한다 — 이 시간대는 전 변형이 기준선보다 기동 min이 8~12 % 빨랐다(기준선을 뜬 때가 더 시끄러웠다는 뜻 · 기준선 다시 뜨기 = 사용자 확인 사항).
2. **cold-s = 손해 없이 얻는 것** — 기동 · 조회 · CLI 전부 대조군과 ±3 % 안 → **S2 채택 후보**(T-548).
3. ~~bin-s가 cold-s보다 큰 것은 fat LTO 인라인 탓 → "본체만 s"는 버린다~~ — **정정(12-03 밤 · 개발)**: 틀렸다. bin-s는 **기호가 남아** 크게 보였을 뿐이다(§4-2-c 함정) — strip 뒤 GUI 23,874,680 B(−15.6 %) · CLI 11,688,504 B(−12.6 %) = cold-s보다 작다(위 표의 bin-s 바이트 값은 기호 포함). 본체를 3으로 두는 이유는 "역효과"가 아니라 **속도를 quick에서만 봤고 cpu3s가 대조군 대비 ≈+6~8 %p 느린 기미**가 있어서다 → 본체 s = 미채택 · 재측정 후보.
4. **all-s = 크기 −26 % · −30 %지만 CPU가 드는 자리에서 느려진다**: `start.*.cpu3s_min` +4.2 %(대조군 −6.2 % · ≈10 %p) · `query.100k.frame_max` +9.6 %(대조군 −1.1 % · ≈11 %p) · 첫 페인트 min ≈4 %p. 허용폭 ±15 % 안이라 REGRESS로 안 잡혔을 뿐이고 quick에는 스크롤 · 큰 파일 · 래스터 부하가 없다 → 채택 전 조건 = `perf.sh --level full` + docs/71 A~G. **현 결론 = 보류(크기가 급해질 때의 카드)** · full 수준에서도 같다(§4-2-b). 중간안 = §4-2-b에서 실측.
5. **thin = 크기 +15 % · 속도 이득 없음(±5 % 안) → 릴리스 프로필로는 기각**. 다만 전체 재빌드 239 s(fat 546 s의 44 %)라 **측정 · 실기용 로컬 Release를 빨리 만드는 프로필 후보**로 남긴다(배포 판은 fat 유지).
6. **빌드 시간 칸 읽는 법** — 같은 `target/var`를 이어 쓴 값이라 변형끼리 직접 비교 금지. 확실한 것 = ① 깨끗한 fat 빌드 546 s ② 의존이 하나도 안 바뀐 재빌드(본체 + fat LTO 링크 두 실행 파일) 419 s = **Release 빌드 시간의 ≈77 %가 본체 codegen + LTO** ③ thin · all-s는 프로필이 전역으로 바뀌어 전체 재빌드(239 · 411 s) ④ wat-off · cold-s · bin-s는 부분 재빌드라 참고값.
7. **메모리 = 전 변형 footprint ±3 % 안**(창 표면 · 결과 데이터는 바이트까지 같음) → **크기 손잡이는 메모리에 영향 없음**.

#### 4-2-b. 변형 측정 2 — 중간안 mid-s + full 수준 [실측](12-03 04:30~04:59 · macOS Intel · Release lite · HEAD 574a7a7a · 개발)

방법 = `target/perf/variants2.sh`(미커밋) → `perf.sh --level full --no-build --only prep,size,startup,scenario,memory,cli --runs 10 --lite-dir` · **대조군 = 현행을 처음과 끝에 두 번(base · base-2)** · 눈금 ×0.93~0.99(NOISY 0) · 전 변형 REGRESS 0 · 원자료 `target/perf/variants2-result.tsv` · `target/perf/full-<이름>/summary.txt`.

mid-s 정의 = 전역 `opt-level="s"` + 다음 14개만 3: nexa-sql · nsql-cli · nexa-gfx · nexa-ctl · nexa-font · nsql-core · nsql-run · nsql-script · nsql-search · nsql-driver-sqlite · nsql-driver-dyn · nsql-abi · libsqlite3-sys · memchr. 빌드 458 s(전체 재빌드).

| 변형 | GUI B | CLI B | GUI `__TEXT` | 기동 cpu3s min(로그인 / 접속 · ms) | 첫 페인트 min(로그인 / 접속 · ms) | 10만 행 fetch ms | CLI 10만 행 min ms |
|---|---|---|---|---|---|---|---|
| base / base-2 | 28,270,640 | 13,376,232 | 27.46 MB | 450 · 460 / 470 · 460 | 430 · 435 / 459 · 449 | 101.5 · 103.6 | 647 · 605 |
| cold-s | 26,672,448(−5.7 %) | 12,253,928(−8.4 %) | — | 450 / 450 | 425 / 437 | 112.3 | 635 |
| **mid-s** | **24,315,920(−14.0 %)** ※ | **10,274,208(−23.2 %)** ※ | 23.50 MB | 460 / 460 | 438 / 438 | 103.4 | 599 |
| all-s | 21,001,232(−25.7 %) | 9,425,512(−29.5 %) | 20.17 MB | 510 / 500(+8~12 %) | 449 / 457(+1~4 %) | 94.7 | 670(+7 %) |

※ mid-s 변형 빌드는 산출물에 기호가 남았다(`__LINKEDIT` 3.50 MB · 파일 27,699,112 / 11,744,936 B · **원인 확정(12-03 밤 · §4-2-c)** = 본체 패키지에 package 설정을 걸면 그 실행 파일에 `strip="symbols"`가 적용되지 않는다). 표의 값은 사본에 `strip`을 돌린 크기 = 배포 판에 해당. 속도는 기호가 남은 판으로 쟀다(기호 유무는 속도에 영향 없다고 봄 · 적용 조각에서 Cargo.toml 정식 프로필 + strip 확인 + 다시 재기).

해석(개발 판단):
1. **mid-s가 지금까지 가장 좋은 손잡이** — GUI −3.95 · CLI −3.10 MB에 속도는 대조군 두 번의 흔들림 안(cpu3s +1 % · 첫 페인트 ±2 % · 조회 +1 % · CLI −4 %) → **cold-s를 대체하는 S2 채택 후보**(T-548). 메모리 = 유휴 · 열기 ±1 % · 10만 행 정점 +2 % / 안정 +5 %(base-2도 +1.5 MB 흔들림이라 판정 보류 · 적용 때 다시 본다).
2. **all-s는 full에서도 CPU 구간 +8~12 % 느리다**(quick의 ≈10 %p와 일치) → 보류 유지. mid-s 대비 추가 이득 3.3 MB의 값이 그 손해다.
3. cold-s의 fetch +10 %는 한 번 값(quick 때 +2.7 %) → 흔들림으로 본다(확정 아님).
4. 큰 파일 `open.{6m,20m,65m}.fill_ms`는 전 변형 0.0 = "다 열릴 때까지" 계측 여전히 없음 · 메모리(65 MB 열기 111~112 MB)는 변형 무관.
5. ~~뜨거운 목록에 본체가 들어가는 것이 맞다 — bin-s 역효과가 방증~~ — 정정: bin-s는 역효과가 아니었다(§4-2-a 해석 3 정정). 본체 3 = 속도 근거가 quick뿐이라 보수적으로 둔 것.

#### 4-2-c. 정식 적용(c6caf36e · D-578 · 사용자 12-03 "추천안대로 진행") [실측](12-03 22:31~22:44 · macOS Intel · Release lite · perf.sh full 빌드 단계 제외 · 눈금 ×0.93)

**프로필 꼴(Cargo.toml `[profile.release]`)** = 기본 `opt-level` 3 유지 + `[profile.release.package."*"] opt-level="s"`(작업공간 밖 의존 전부 · 형제 저장소 nexa-ui · nexa-license 포함) + 그중 3으로 되돌린 것 = nexa-gfx · nexa-ctl · nexa-font · libsqlite3-sys · memchr + 작업공간의 차가운 14개 s = nsql-bookmarks · nsql-catalog · nsql-ddl · nsql-ext · nsql-format · nsql-i18n · nsql-io · nsql-json · nsql-license · nsql-log · nsql-net · nsql-seq · nsql-settings · nsql-vault. 본체(nexa-sql · nsql-cli) · nsql-core · run · script · search · abi · 드라이버 어댑터 전부(nsql-driver-* · nsql-drivers)는 기본 3 — SQLite 밖 드라이버의 행 디코드는 실측 전이라 보수적으로 3 · **드라이버의 외부 의존은 s = 미측정 위험**.

| 지표 | 적용 전 | 적용 뒤 |
|---|---|---|
| GUI | 28,270,640 B | **24,364,936 B(−13.8 %)** |
| CLI | 13,376,232 B | **10,343,736 B(−22.7 %)** |
| `__LINKEDIT` | — | 114,688 B(기호 제거 정상) |
| Release lite 빌드 | 546 s(깨끗한 폴더) | 494 s |
| 기동 첫 페인트 min(로그인 / 접속) | 430 · 435 / 459 · 449 ms(밤 대조군) | 420 / 437 ms |
| 기동 cpu3s min(로그인 / 접속) | 450 · 460 / 470 · 460 ms | 460 / 460 ms |
| 10만 행 fetch · CLI 10만 행 min | 101.5 · 103.6 ms · 647 · 605 ms | 103.3 ms · 612.3 ms |
| 유휴 메모리(로그인 / 접속) · 10만 행 안정 | — | 66.8 / 36.3 MB · 53.0 MB |

시간 지표 REGRESS 0.

- ★ **함정 — 본체 패키지에 package 설정을 걸면 strip이 빠진다**: `[profile.release.package.nexa-sql]`(또는 nsql-cli)을 두면 그 실행 파일에 `strip="symbols"`가 적용되지 않는다 — 기호가 남은 변형은 본체를 건드린 bin-s · mid-s 둘뿐(cold-s · all-s · base는 정상). 그래서 "기본 s + 본체 3"이 아니라 **"기본 3 + 차가운 것만 s"** 꼴로 적었다. 첫 시도(본체에 설정을 건 꼴 · 참고) = GUI 27,743,240 B(기호 포함) · full PASS 32 · NOISY 2(눈금 ×1.19) · `build.edit.i18n_add_s` 36.2 s.
- **기준선** = 크기 지표 8개(`size.*`)만 새 값으로 갱신(사용자 확인 = "추천안대로"). 시간 · 메모리 · 눈금 · `build.edit.i18n_add_s`는 **다시 뜨기로 결정됨 · 실행 대기**(조용하고 화면 상태가 고정된 때 · §3-3 규칙 7).
- **남음** = docs/71 A~G(스크롤 · 래스터 부하) 점검 · Windows · Linux 크기(다음 릴리스 CI 산출물) · ~~드라이버 디코드(외부 의존 s) 실측~~(✓ 12-04 — 확장 드라이버 cdylib 새 프로필 대 이전 프로필(전부 3) · 로컬 컨테이너 20만 행 × 6열 `nsql run` wall min: PG 2172 · 2088 / 2187 · 2158 · MySQL 2010 · 2040 / 1957 · 2047 · MariaDB 1736 · 1784 / 1785 · 1748 · SQL Server 3562 · 3552 / 3563 · 3559 ms = ±3 % 안 · 드라이버 파일 pg −33.9 % · mysql −30.1 % · mssql −8.3 % · 한계 = wall에 서버 · 전송 · 출력 포함(디코드 단독 벤치 없음) · Oracle · ODBC · Db2 · ClickHouse · DuckDB 미측정 · journal 12-04 §1) · 본체 s 재측정 후보. 다음 릴리스부터 3-OS 배포 판에 반영.

### 4-3. "분리"의 원칙

이미 있는 장치(드라이버 확장 = 서명된 cdylib 패키지 · 접속 때 자동 설치 · 오프라인 번들 · 따로 버전 · D-350)를 **기능 묶음**으로 넓힌다 — 새 장치를 만들지 않는다. 후보 = 내보내기 형식(S4) · 아이콘 묶음(S5 · 코드가 아니라 자원). 본체에 남길 기준 = 기동 · 조회 · 편집 · 탐색의 뜨거운 길. WASM 플러그인(docs/75)은 정책 층 확장용이라 무거운 기능을 옮기는 길로 쓰지 않는다(인터프리터 속도 · 75 §0-2).

## 5. 빌드 구조 — 빠른 빌드 · 배포

### 5-1. 사실

| 무엇 | 값 | 뜻 |
|---|---|---|
| 깨끗한 Debug(`target/r2`) | 4분 25초 · 단위 463 · 합 3,125 s [실측] | 꼬리 = aws-lc-sys 빌드 스크립트 153 · nexa-ctl 101 · syn ×3 ≈90 · unix-odbc 86 · rust_xlsxwriter 85 · libsqlite3-sys 82 · bin 41 s(시작 224 s = 의존 대기) |
| 증분(touch · 3회 중앙값) | menus 6.9 · i18n 7.9 · settings 8.1 · core 11.6 · nexa-ctl textbox 13.6 s [실측] | **하한**(내용 불변) · i18n touch 내역 = bin 10.8 s(77 %) + 6크레이트 4.2 s |
| bin 한 크레이트(처음부터 · `-Z time-passes` · `RUSTC_BOOTSTRAP=1` · 측정 폴더만) | 60.4 s = 빌림 검사 15.5 · 코드 생성 24.7(단형화 수집 10.4 · IR 12.9 · LLVM 12.0 병렬) · 매크로 전개 2.8 · **링크 1.3 s(2 %)** · 최대 RSS ≈1.57 GB [실측] | 링커 교체는 효과 없음 |
| 시험 빌드 · clippy(잎 파일 touch 뒤 · 예열 뒤 둘째 값) | `build.test_norun_s` **8.5 s**(앞 실행 8.9) · `build.clippy_tests_s` **11.0 s**(앞 실행 11.9) [실측 · perf.sh full 12-03] | 2단계 값 45 · 62 s는 차가운 값(그 폴더 첫 구성 빌드 · clippy 의존 320 크레이트 검사)이었다 — 편집 한 주기 비용이 아니다 |
| 증분(perf.sh full · touch · 3회 중앙값 · `target/perf-build`) | `build.incr.bin_leaf` 7.3(7.2~8.6) · `i18n` 9.2(9.2~9.4) · `settings` 8.9(8.7~9.0) · `core` 12.4(12.2~12.7) · `nexa_ctl` 15.1(13.6~15.6) s [실측] | 2단계 touch 값(6.9~13.6 s)과 같은 수준 |
| 내용 변경 증분(맨 위 주석 한 줄 덧붙였다 되돌리기 = 줄 번호 전부 밀림) | `build.edit.bin_leaf` 7.0(6.9~11.9) · `build.edit.i18n` 8.3(7.9~16.3) s [실측] | touch와 같은 수준 · 단 3회 중 첫 회가 11.9 · 16.3 s로 튄다 |
| 문구 추가 증분(Debug · `target/perf-build` · 12-03 04:10~04:40 · 조용할 때 · 눈금 ×1.01 · 3회 중앙값) | `build.edit.i18n_add_s` **31.3 s** = 같은 실행 `build.edit.i18n_s`(주석 한 줄) 9.1 s의 **3.4배** [실측] · 같은 실행 나머지 = incr bin_leaf 8.6 · i18n 10.1 · settings 9.3 · core 13.9 · nexa_ctl 13.5 · edit.bin_leaf 7.5 · test_norun 8.9 · clippy_tests 12.0 s(전부 PASS) | 비싼 것 = 열거형 꼴 변화 |
| 문구 편집 종류별(`cargo --timings` · 기계 부하 load 5~10 · 절대값은 위보다 큼 · **비율만**) | 주석 맨 위 한 줄 = 전체 16.8~20.2 · bin 12.5~14.3 · nsql-i18n 2.3~2.6 s · 기존 문구 번역 글만 수정 = 16.6 · bin 12.4(주석과 같음) · 문구 추가(끝) 44.5 · bin 38.1 · 추가(중간) 41.8 · bin 34.9 · 삭제 41.4~41.9 · bin 34.4~34.7 s [실측] | 다시 도는 단위는 어느 경우든 7개(nsql-i18n · settings · vault · bookmarks · license · run · nexa-sql bin)로 같고 **차이는 전부 bin 한 덩어리** · 끼우는 자리(끝 · 중간)는 무관 |
| Release lite | 9분 18초(fat LTO · codegen-units 1 · 2단계) · 깨끗한 폴더 546 s(변형 측정 base) [실측] | 배포 한 번의 몸통 |
| Release 재빌드(의존 불변 · main.rs touch) | 419 s = 깨끗한 빌드의 ≈77 % [실측 · §4-2-a] | 본체 codegen + fat LTO 링크(두 실행 파일)가 몸통 · 의존 빌드는 ≈23 % |
| Release thin LTO + codegen-units 16 | 전체 재빌드 239 s(fat의 44 %) · 크기 +15 % · 속도 ±5 % [실측] | 배포 기각 · 로컬 측정 · 실기용 빠른 프로필 후보 |
| 전례 | 확장 4천 줄을 크레이트로 뗀 시범 = 증분 +0.5~1.2 s([기록] T-515 · D-528 버림) | 크레이트 분리는 증분 빌드를 빠르게 하지 않았다 |

### 5-2. 판단(12-03 perf.sh full 값으로 확정)

1. **본문 편집의 한 주기 ≈30 s**(증분 빌드 7~15 s + 시험 빌드 ≈9 s + clippy ≈11 s) — 어느 크레이트를 고쳐도 차이는 수 초다. 그래서 **순수 로직 lib 분리(R5 · T-550)는 본문 편집 기준으로 보류 — 근거 없음**: 시험 빌드가 이미 ≈9 s이고, 크레이트를 뗀 시범(T-515)은 증분을 늘렸다. 다시 꺼낼 조건 = 시험 · clippy 증분이 크게 늘었을 때(perf.sh `build.*` REGRESS) · **또는 `build.edit.i18n_add_s`(판단 5)**.
2. 깨끗한 빌드의 꼬리(aws-lc · odbc · sqlite C 빌드)는 CI 캐시가 받치고 로컬에서는 드물다 → S3가 되면 aws-lc 몫이 준다. 그 밖은 손대지 않는다.
3. i18n · settings 허리 파일을 표 생성으로 바꾸는 안(93 §8) = **본문 · 번역 글 편집에는 효과 작음 — 하지 않음**(i18n touch 9.2 · 내용 변경 8.3 s · 번역 글만 고치기 = 주석과 같음 · bin 잎 7.0~7.3 s와 2 s 안팎 차이). 문구 추가는 판단 5.
4. 빌드 쪽에 남는 손잡이 = 깨끗한 빌드 꼬리(드묾) · CI 소요. Release는 **본체 codegen + fat LTO가 ≈77 %**(재빌드 419 / 546 s [실측 §4-2-a]) — thin LTO는 239 s로 줄지만 크기 +15 %에 속도 이득이 없어 **배포 판은 fat 유지** · thin은 측정 · 실기용 로컬 Release 프로필 후보로만(채택은 별도 조각 · 사용자 확인) · CI는 OS별 병렬이라 전체 릴리스 시간의 몸통인지부터. 부분 배포는 이미 있다(드라이버 확장) → S4 · S5가 범위를 넓힌다.
5. **문구(`Msg`) 추가 · 삭제 = 31.3 s(주석 9.1 s의 3.4배 · 한 주기 ≈+22 s)** — 이 저장소는 기능 조각마다 문구를 더하므로 빈도가 높다. 비싼 까닭 = 열거형 꼴이 바뀌면 `Msg`를 쓰는 본체 함수 전부가 증분 캐시에서 무효(다시 도는 단위 수는 같고 bin 한 덩어리만 커진다). **끼우는 자리(끝 · 중간)는 무관 → "문구는 맨 끝에 더하라" 같은 규칙은 효과 없음(쓰지 않는다)**. 후보 대책(전부 **[미측정]** · 채택 = 사용자 결정 대기): ① 본체 bin을 기능 lib 여러 개로 나눠 병렬 · 부분 재컴파일(R5 · T-550 확대) ② `Msg`를 영역별 열거형으로 쪼개기 ③ 문구 열쇠를 열거형이 아닌 꼴로(큰 변경 · 비권장).

### 5-3. 하지 않을 것(근거 있음)

링커 교체(lld · mold — 링크 2 %) · 크레이트 잘게 쪼개기(T-515) · 공용 dylib(DR-27) · nightly 전용(Cranelift · 병렬 프런트엔드 — 재현성).

## 6. 로드맵(조각 · 지표 · 순서)

| 순서 | T | 조각 | 지표 키 → 목표 | 크기 | 선행 · 결정 |
|---|---|---|---|---|---|
| R0 | T-545 | `scripts/perf.sh` + 기준선(mac) + 이 문서 · 허용 편차 조정(기준선 3회 뒤) · Linux · Windows 부품 연결 · CI size 대조 | 흐름이 3-OS에서 돈다 | 중 | 진행 중 |
| R1 | T-546 | 기동 `resumed` 구간 계측 + 빈 창 바닥 측정 | `start.phase.*` 분해 · 바닥 대비 | 소 | R0 · mac 예산 S-14 재정의(사용자) |
| R2 ✓ | T-547 | **적용됨(5b29d1a2 · D-579 ①)** · `wat` 끄기(S1) | `size.gui_bytes` −605 KB [실측 변형] · .wat 로드 불가 확인 | 소 | D-336a |
| R3 ✓ | T-548 | **적용됨(c6caf36e · D-578 · §4-2-c)** — GUI −13.8 % · CLI −22.7 % · 시간 REGRESS 0 · 남음 = 71 A~G · Windows · Linux 크기 · 드라이버 디코드 · 중간안 mid-s(S2 · cold-s 대체) | `size.gui_bytes` −3.95 MB · `size.cli_bytes` −3.10 MB [실측 변형 · strip 뒤] · full 속도 REGRESS 0 · 71 A~G | 소 | D-332 · 사용자 |
| R4 | T-549 | 창 표면 풀 상한 · 가려진 창 회수 | `mem.rows100k.peak_mb` 133 → 95 · `mem.login.idle_foot_mb` 66 → 45 | 중 | R1 |
| R5 | T-550 | ⏸ 순수 로직 lib 분리 — **본문 편집 기준 보류 · 근거 없음**(시험 빌드 8.5 s · clippy 11.0 s · T-515 전례) · 문구 추가 31.3 s(3.4배) 대책 후보(본체 기능 lib 분할 · `Msg` 영역별 열거형)는 [미측정] | 다시 꺼낼 조건 = `build.test_norun_s` · `build.clippy_tests_s` REGRESS · `build.edit.i18n_add_s` 대책 채택(사용자) | — | 사용자 결정 |
| R6 | T-551 | TLS 공급자(S3) — lite TLS 사용처 확인부터 | `size.cli_bytes` −1.2 MB | 중 | D-348 · D-331(사용자) |
| R7 | T-552 | 부분 다시 그리기(T-198) | 2 MB 타이핑 편집기 몫 9 → 3 ms | 대 | R1 · R4 · T-198 보류 해제(사용자) |
| R8 | T-553 | 내보내기 형식 확장 분리(S4) | `size.cli_bytes` −2.1 MB | 대 | DR-3 원장(사용자) |
| R9 | T-554 | 결과 데이터 열 지향(T-102) | `mem.rows100k.settled.resultdata_mb` 21.3 → 11 | 대 | 측정 조각 · D-486 보류 해제(사용자) |
| R10 | T-555 | 긴 줄 폭 캐시 띠 단위 | 32 MB 한 줄 열기 7.1 s → 1 s | 중 | — |
| R11 | T-556 | 아이콘 묶음(S5) · mac 아키텍처별 dmg(S6) | 크기 · 내려받기 | 중 | D-330 · 배포 형식(사용자) |

**남은 측정(§3 흐름에 넣을 것)**: ~~`Msg` 하나 추가 증분~~(✓ 12-03 `build.edit.i18n_add_s` 31.3 s · 기준선 편입 = 사용자 확인) · 문구 추가 대책 ①② 시범 값 · 큰 파일 "다 열릴 때까지" 시간(`open.*.fill_ms` = UI 스레드 몫 0.0 ms뿐 · 적재는 스레드) · CLI render 단계 · `resumed` 내부 · 입력 가능 시점 · 드라이버 확장 dlopen · Oracle 외 접속 · 종료 · Apple Silicon / Universal · Linux · Windows 같은 HEAD · ~~프로필 중간안~~(✓ 12-03 mid-s §4-2-b) · mid-s 정식 프로필 적용 뒤 full + 71 A~G(스크롤 · 래스터 부하) + strip 확인 · 뜨거운 목록 줄이기 · 늘리기 · mid-s 10만 행 메모리 안정 +5 % 재판정 · Windows · Linux 크기.

**사용자 결정(12-03 밤 · [D-578 · D-579](10-decision-record.md) · journal 12-03 §9 · §10)**: S2 = ✅ 적용(D-578) · 기준선 = 다시 뜬다(크기 8개 갱신 · 시간 · 메모리 실행 대기) · **S1 `wat` = 끈다**(T-547 · 지연 로딩 가능성 조사 T-557) · **문구 추가 대책 = 작은 실험으로 먼저 잰다**(T-550 · main 반영 없음) · **thin 로컬 프로필 = 두지 않는다** · **mac 기동 예산 = 바닥(T-546)을 잰 뒤 정한다**(그때까지 300 ms 유지 + "초과 · 원인 조사 중") · **S3 TLS = 변형 빌드로 먼저 잰다**(T-551) · **S4 내보내기 분리 = 보류 유지**(D-432) · **S5 아이콘 = 보류 유지**(D-330) · **S6 아키텍처별 dmg = 하지 않음(Universal 유지)** · **T-198 · T-102 = 보류 유지**(D-437 · D-486 · T-198은 T-549 창 표면 수 먼저).

**남은 사용자 결정**: T-550 실험 결과 뒤 대책 채택 여부 · T-551 변형 측정 결과 뒤 전환 여부 · T-546 뒤 mac 기동 예산 값 · T-557 조사 결과 뒤 구현 여부 · 기준선 갱신(매번).
