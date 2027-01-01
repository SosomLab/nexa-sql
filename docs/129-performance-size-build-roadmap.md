# 129 — 성능 · 메모리 · 크기 · 빌드 구조 로드맵 + 정규 측정 흐름

> 📐 **초안(12-03 · 협업 작성 · 개발 결론 초안이 뼈대)** — 사용자 12-03 지시 둘: ① "전체 실행 속도를 각 구간별로 측정하고 메모리 사용량 역시 구간별로 측정 · 속도 향상 및 메모리 사용량 절감이 가능한 기법/기술을 연구 · 실행 파일의 용량을 줄이고 필요하면 분리하는 방법을 연구 · 수정 시 컴파일되는 크레이트가 큰 경우를 고려해 소스 모듈화를 통해 빠른 빌드 및 배포가 가능하도록 전반적인 구조 변경에 대해 깊은 연구" ② "이번 측정/연구/설계는 향후에도 계속 사용할 내용이고 정규화된 검증 방법을 통해 지속적으로 시도/관리 · 결론이 정리되면 기존 문서 및 기법들과 함께 최신화하고 지속적으로 관리".
> 근거 = 1단계 조사(협업 · 읽기 전용 · 하위 에이전트 3) · 2단계 실측(협업 · 12-03 01:13~02:05 · HEAD 7ee16fa8 · macOS Intel i9-9980HK · Retina 3072×1920 · Release lite x86_64 · 원 로그 `target/perf/stage2-20261203-0113/`) · `scripts/perf.sh` 첫 실행(개발 · 12-03 02시대) · 크기 · 빌드 변형 측정(개발 · 12-03 03:00~04:03 · HEAD a2321804 · `target/perf/variants.sh` 미커밋 · 변형마다 `perf.sh --level quick --runs 10 --lite-dir` · 원자료 `target/perf/variants-result.tsv` · `target/perf/var-<이름>/summary.txt`) · 코드 읽기 · [journal 12-03 §3 · §5](journal/2026-12-03.md).
> 표기: **[실측]** = 이번에 잰 값 · **[기록]** = 앞선 문서의 값(날짜 · 판 · OS 함께) · **[추정]** = 재지 않은 판단(착수 전에 잰다).
> 원칙: 조각마다 **지표 키 · 지금 값 · 목표 값**을 먼저 적고 `scripts/perf.sh`로 전후를 잰다. 재지 않은 "빨라질 것"은 계획에 넣지 않는다. 이 문서가 **수치의 원장**이다 — 다른 문서(26 · 39 · 45 · 71 · 80 · 93 · 120 · 30)는 자기 절에서 여기로 링크한다.

## 0. 한 장 요약

| 축 | 지금 [실측] | 가장 큰 몫 | 먼저 할 일 |
|---|---|---|---|
| 기동(mac) | `main` → 창 보임 380 ms · 첫 페인트 끝 465 ms(누적 · 12-03 실제 창) · **빈 창 바닥 = 첫 프레임 끝 293 ms(실제 창) · 207 ms(헤드리스) → 예산 S-14 = 빈 창 바닥 + 150 ms로 다시 정함(D-580 · 이 맥 ≈445 ms · 12-04 실제 창 +112~130 ms = OK)**(§1-1-a) | 앱 조립 ≈160 ms(그중 글꼴 28~35 · 이벤트 루프 생성 ≈85) · **창 생성(`resumed` 안) ≈220 ms** · 첫 페인트 ≈85 ms | R1 `resumed` 구간 계측 + 빈 창 바닥 |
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
  0. ✓ **R1 계측 끝(12-04 · §1-1-a)** — 바닥 = 실제 창 293 ms · 헤드리스 207 ms.
  0-a. ✓ **12-20 Dock 아이콘(a4d1cfb2)** — `resumed` 들어가서 창을 만들기 전 69~75 ms가 `icon::set_dock_icon()`(256px 4×4 슈퍼샘플 래스터 ≈20 ms + AppKit NSImage · `setApplicationIconImage` ≈50 ms [추정]) → 주 창 첫 그리기 뒤 다음 `about_to_wait`로 미룸 · 전후(`opt-1220-boot1` → `boot2` · 헤드리스 · 눈금 ×1.20 · ×1.21 = NOISY = 전후 대조만) `start.login.paint_min_ms` 504 → 435 · `appwin_min` 411 → 344 · `over_floor_ms` 213 → 135 · `cpu3s_min` 560 → 540 · 조용할 때 재측 → 기준선(사용자) · [journal 12-20 §5](journal/2026-12-20.md).
  1. (12-03 계획) **R1 계측부터** — `resumed`의 단계 표식을 perf.sh가 구간(`start.phase.*`)으로 읽게 하고, 빈 winit 창 하나만 띄우는 기준 프로그램(= 이 OS의 바닥)과 견준다. 바닥이 ≈200 ms면 mac 예산(S-14)을 OS별로 다시 정한다(사용자 결정 · DR-17 · 39 §6).
  2. 첫 페인트 전에 없어도 되는 것(탐색기 · 결과 그리드 · 미니맵 · 상태줄 세그먼트)의 초기화 · 래스터를 첫 프레임 뒤 유휴로(61 §1-8 지연 로딩) [추정].
  3. 로그인 화면이 접속 화면보다 큰 몫(창 고정 66.1 vs 35.9 MB) = 로그인 창과 주 창 표면이 함께 살아 있는 것으로 [추정] → R4. **12-09 확인(T-549)** = 로그인 화면 IOSurface 42 MB · 접속 상태 19 MB → 차이 23 MB = 접속 창 풀(유휴 해제가 메인 창에만 걸려 있었음) → 모든 창에 적용 뒤 51.0 MB.

### 1-1-a. 빈 창 바닥(T-546 · R1 · 12-04 [실측] · `crates/nexa-sql/examples/bare_window.rs` · 지표 `start.floor.*_min_ms` · 가장 빠른 실행 · 누적 ms)

조건 = macOS Intel · Release lite(중간안 + `wat` 끔) · 창 1400×900 · 모니터 1(배율 2)에 고정 · 헤드리스 = 12-04 00:5x~01:3x · 실제 창 = 12-04 00:1x(옛 판).

| 단계 | 바닥(헤드리스) | 앱(헤드리스) | 바닥(실제 창) | 앱(실제 창) |
|---|---|---|---|---|
| 이벤트 루프 생성 | 82 | ≈123(글꼴 33 포함) | 78 | — |
| `resumed` 진입 | 118 | ≈258 | 118 | — |
| 창 생성 | 183 | 290~294(app-win) | 187 | — |
| 창 보임 | (없음) | (없음) | 268 | 338~345 |
| 첫 프레임 끝 | 207 | 364~371 | 293 | 405~423 |

- **mac 예산 S-14 300 ms = 실제 창 빈 창 바닥(293 ms)과 같은 값 = 달성 불가능한 예산이었다.** 앱이 바닥 위에 쓰는 몫 = 창 보임 ≈70 ms · 첫 프레임 ≈110~170 ms(= 앱 조립 ≈80 + 첫 페인트 ≈60~85 − 겹침).
- → ✅ **사용자 결정 12-04(D-580)**: mac 기동 예산 S-14 = **그 기계의 빈 창 바닥 + 150 ms**(고정 300 ms 폐기 · 이 맥 ≈445 ms · 버린 선택지 = 바닥 + 100 · 고정 450 · 300 유지). 지표 = `start.login.over_floor_ms`(앱 첫 페인트 min − 바닥 첫 프레임 min · 8382d44b · 요약 머리 줄 판정) · **판정은 실제 창(`--visible`)에서만** = 12-04 실측 +112~130 ms(OK) · 헤드리스는 참고값(+139~157 ms · 기준선 157 info). Windows · Linux = 바닥 미측정(종전 300 ms 그대로).
- 헤드리스 값에는 "창 보임" 단계가 없다(창 서버에 올리지 않는다) → 헤드리스 "첫 프레임"과 실제 창 "첫 페인트 끝"은 직접 비교하지 않는다(§3-1).

### 1-2. 조회(10만 행 × 5열 · SQLite)

- CLI wall 682.7 ms(중앙값 · 같은 날 perf.sh min 572 ms) · 앱 안 `--timing` = connect 2.2 · execute 0.13 · **fetch 88.9 ms(21.3 MB · 행 생성 포함)** · 합 89 ms [실측]. → 나머지 ≈590 ms는 SQLite 실행이 아니라 **프로세스 기동 · 결과 글 만들기(grid 형식 · stdout = /dev/null) · 종료**다(render 단계가 `--timing`에 찍히지 않음 = 계측 빈 곳).
- GUI 첫 페인트 프레임 최대 53.5 ms([기록] 11-01) · 이번 전수 s7 프레임 평균 18.4 · 최대 78.0 ms(grid 2.9 · chrome 4.6 · top 3.4) [실측].
- 계측 빈 곳 = CLI render · Compose · Receive · Navigate · Cleanup(26 §) · Oracle 외 접속 구간 → Timeline에 단계 추가(각 층은 자기 단계만).

### 1-3. 편집기

- 2 MB 끝에 150회 붙이기 · 헤드리스: 프레임 평균 16.8~17.9 ms · 편집기 9.0~10.1 · chrome 2.7~2.9 · present 2.3 ms [실측] · [기록] Windows 11-03 10.2(편집기 6.24).
- 원인 [추정] = Retina 화소 수 → **R7 부분 다시 그리기**(T-198 ⏸): 글자 하나 입력 = 그 줄(과 캐럿 줄)만 래스터 + 그 사각형만 present. 기대 = 편집기 몫 9 → 3 ms [추정].
- 값 창 32 MB 한 줄 = 열기 7.14 s · RSS +322 MB([기록] Linux 11-29) → **R10** 접두 폭 캐시를 띠 단위(예: 64 KB) · 필요할 때만. 목표 = 1 s 이하 · 추가 메모리 ≤ 파일 크기 0.5배. **12-10 1단계(Debug 측정 · `scripts/perf-longline.sh`)** = 32 MB 열기 7.38 → 1.60 s(3da8c2d 이중 측정 제거 포함) · 다시 그리기 552 → 48 ms · RSS +322 → +195 MB · HWM 605 → 347 MB(남은 +195 MB의 큰 몫 = 접두 폭 `long_w` 글자당 4 B = 2단계). **12-11 2단계(Debug · 같은 측정)** = 띠 표(nexa-ui 2ccd966) → 열린 뒤 +194 → +66 MB · HWM 348 → 221 MB → 값 창 사본 제거(e95b692d) → **+34 MB · HWM 187 MB** · 열기 1.60 s 그대로 · 다시 그리기 49 → 37 ms(journal 12-11 §6).
- 70만 줄 첫 그리기 1,328 ms([기록] Windows 11-03) → 줄 폭 최댓값 계산을 보이는 구간 + 유휴 분할로 [추정].
- 65 MB 파일: `[load] fill` 0.0 ms(UI 스레드 몫 없음) · 2 MB 3.9 ms [실측].

### 1-4. Go to Anything(Ctrl+P) — 열기 · 글자당 거르기(12-05 · [실측] · 커밋 232ec257 · T-559 · T-560)

> 사용자 12-05 "go to anything 의 동작 속도가 너무 느린것 같아. 전체 점검 진행". 측정 = 개발 · macOS Intel · Release lite · 헤드리스 · 진단 스크립트 `target/goto-perf/run.sh`(미커밋 · `NSQL_TRACE_PALETTE=1`) · 4만 줄 문서를 연 상태 · **정규 흐름 밖**(perf.sh 단계 = T-560).

| 지표 | 조건 | 전 | 후(232ec257) |
|---|---|---|---|
| 다시 열기 | 2만 파일 | 73~83 ms | **28~29 ms** |
| 글자당(이어 칠 때) | 2만 파일 | 9~16 ms | **4.8~7.9 ms** |
| 글자당(새 질의 `zzzz` · `cf35`) | 2만 파일 | 10~15 ms | 9~11 ms |
| 다시 열기 | 10만 파일 | 220 ms | **109~114 ms** |
| 글자당(이어 칠 때) | 10만 파일 | 35~66 ms | 14~34 ms |
| 글자당(새 질의) | 10만 파일 | 52~57 ms | 36~44 ms |
| 아웃라인 첫 계산 | 4만 문장 | Debug에서 **150 s 넘게 멈춤**(Release 전 값 미측정) | Release 247~265 ms(Debug 1.49 s) |
| 프레임(창 전체 다시 그리기) | 1400×900 헤드리스 | — | 평균 ≈12.8 ms(chrome 3.0~3.5 · editor 3.3~3.5 · explorer 1.2 · top 2.3 · present 1.8~2.0) · 미조치 |

- **고친 것 6(232ec257)** = ① 아웃라인 `line_of`가 심볼마다 문서 처음부터 줄바꿈을 셈(심볼 × 문서 = 제곱 · sample 스택 765/765 = `goto_symbol_items → Intel::outline_for → outline → scan_item → line_of`) → `fill_lines`(줄바꿈 위치 한 번 + 이분 탐색) ② 글자를 덧붙이면 직전 통과 후보만 재채점(`PassCache`) ③ 후보당 할당 · 이름 경계 탐색 제거(`Tok` · `Src.name_end`) ④ ASCII 바이트 채점 ⑤ 열 때 문서 통째 복사 2회 제거(심볼 = 캐시가 묵었을 때만 · `%` 줄 = 지연 로딩 `goto_lines_pump`) ⑥ 파일 라벨 빠른 길 · `lower_norm`.
- **조사(협업 · 코드 판독) 대조** = ① 글자마다 전체 재채점 ② 후보당 할당 ④ 열 때 재구성 = 확인 · ③ 창 전체 다시 그리기 = 수치만 확보 · 미조치 · ⑤ 열거 중 100 ms마다 전량 재채점 = 미측정 · 미조치. 조사가 놓친 것 = 아웃라인 첫 계산의 제곱("rev 캐시"까지만 봄).
- ✅ **예산 = 사용자 결정 12-05 D-583 ③(제안값 채택)** = 파일 2만 개 기준 **글자당 ≤ 10 ms · 열기 ≤ 30 ms**(Release · 71 §13 완성 팝업 기준과 같음 · Debug 글자당 ≤ 15 ms) — 2만 파일 = palette-1~3 모두 통과 · **10만 파일(글자당 18~33 ms) = 예산 밖 · 알려진 한계** → T-559. `gfx.partial_redraw`(T-559 e) = 기본 꺼짐 유지 + 켠 상태 측정만(D-583 ④ · D-482 ② 유지). → **측정 ✓ = 효과 0**[실측 · macOS Intel · Release lite(target/lite · 12-05 03:04 빌드) · 헤드리스 · 격리 홈 · 2만 파일 + 4만 문장 문서 · 진단 스크립트 각 1회](끔 평균 13.64 · 최대 58.16 ms / 켬 13.54 · 51.97 ms · partial 프레임 0 · 원인 = `redraw_rect` 호출 자리가 캐럿 깜빡임뿐이고 팔레트 입력은 전체 `redraw()` · 프레임 구성 = chrome 3.84 · editor 3.49 · top 2.29 · present 1.93 · explorer 1.23 · grid 0.86 ms) · 남음 = 팔레트 사각형 요청 개발 여부(사용자 결정 대기 · journal 12-05 §22).
- **미확인** = 실제 창 체감 · 한글 조합 입력 · Windows · Linux · 사용자가 느리다고 본 실제 조건.
- ★ **12-05 정규 흐름 첫 값(perf.sh `--only palette` · 50d0d5c3 스크립트 · 코드 ef051755 · Release lite · 헤드리스 · 눈금 ×1.05 · `target/perf/palette-1`)** = `palette.open_build_ms` 21.64 · `palette.reopen_ms` 2.31 · `palette.key_extend_ms` 5.88 · `palette.key_fresh_ms` 9.31 · `palette.candidates` 20003 · 기준선 = NOBASE(등록 = 사용자 확인 뒤) · 예산 대조(협업 제안값 · 사용자 확인 전) = 글자당 ≤ 10 ms ✓ · 열기 2만 파일 ≤ 30 ms ✓.
- ★ **12-05 3차 = T-559 (c)(d)(8d79d7e2)** [실측 · Release lite · 헤드리스 · 진단 스크립트 · 10만 파일 · 전(ef051755) → 후] = 열거 중에 친 질의 `order c` 재채점 3회 · 합 60.8 ms · 최대 34.1 ms → 4회 · 합 37.7 ms · 최대 13.8 ms(호출 수가 적어 원래도 부담이 작았음 = 조사의 "누적 O(n²/배치)" 우려는 이 규모에서 크지 않았다) · 한글 질의 `주문` 20.3 → 5.5 ms / **perf.sh `--only palette` 두 번째**(`target/perf/palette-2` · 눈금 ×1.00) = open_build 24.68 · reopen 4.39 · key_extend 4.55 · key_fresh 5.30 ms — 첫 번째(×1.05 · 21.64 · 2.31 · 5.88 · 9.31)와 **실행 사이 흔들림이 큼**(reopen 2.31 ↔ 4.39 · key_fresh 9.31 ↔ 5.30 = 뒤의 것은 (d)의 효과일 수 있음 · 가르지 못함) → 기준선은 허용 편차를 넓게(T-545).
- ★ **12-05 4차 = T-559 (b)(a597ebbd)** [실측 · Release lite · 헤드리스 · 진단 스크립트 · 2만 파일 + 4만 줄 문서] = **첫 열기 232~270 → 1.69 ms**(@ 심볼용 아웃라인을 열 때 구하지 않음 · 계산은 @ · # 모드에 들어갈 때 = 없어진 것이 아니라 옮겨짐 · 그 시간은 계측 줄이 없어 재지 않음) / perf.sh `--only palette` 세 번째(palette-3) = open_build 26.00 · reopen 4.06 · key_extend 5.29 · key_fresh 8.00 ms → **세 번의 범위** = open_build 21.64~26.00 · reopen 2.31~4.39 · key_extend 4.55~5.88 · key_fresh 5.30~9.31 ms(실행 사이 흔들림 = 기준선 허용 편차 참고).
- ★ **12-05 2차 = T-559 (a) 목록 재사용(c277cac1)** [실측 · 같은 조건] = 다시 열기 2만 파일 28~29 → **4.8 ms**(목록을 처음 만드는 한 번 = 24 ms) · 10만 파일 109~114 → **14.1 ms**(처음 한 번 = 111 ms) · 글자당 = 변화 없음(2만 4.5~9.8 · 10만 17.7~33 ms) · 설정 `project.goto_cache_secs`(기본 300 · 0 = 끔 = 팔레트가 닫힌 채 이 시간이 지나면 준비한 목록을 놓는다).

## 2. 메모리 — 구간별(footprint MB · 판정은 footprint · RSS는 참고)

| 시점 | 합계 | 창 표면 | 결과 데이터 | 비고 |
|---|---|---|---|---|
| 로그인 유휴 | 86.6 → **66.1**(창 고정) → 51.0(12-09 T-549) → **43.4**(12-20 staging 회수 · 2b4dde65 · nexa-ui 57e9e44) | — | 0 | [실측] 창 크기 미고정 → perf.sh 1400×900 고정 · 12-20 = 목표 45 달성 |
| 접속 유휴 | 56.1 → **35.9**(창 고정) | 19.8 → 19.2 | 0 | [기록] 11-01 25.6 · 남는 차이 ≈+10 MB = 원인 미상 [추정] |
| 10만 행 직후(정점 · +6.5 s) | 132.8~134.7 | **79.3** | 21.3 | [실측] 창 미고정 · 3회 |
| 10만 행 안정(전수 s7 +13 s) | 75.5 | (미분해) | 21.3 | [실측] |
| 결과 탭 닫은 뒤 | 56.6~59.9 | 19.8 | 0 | 표면 해제 시점에 따라 38 ↔ 79 MB로 흔들림(perf.sh) → info |
| `mem.trim` 뒤 | 56.6~57.1 | 19.8 | 0 | |
| 65 MB 파일 직후(+2 s) | 221.6 | 79.3 | 본문 72.9 | 일시 버퍼(디코드 사본) [추정] |
| 65 MB 파일 +20 s | 162.0 | 19.8 | 본문 72.9 | 본문 = 파일×1.12(적정) |
| 큰 파일(창 고정 · perf.sh full) | 6 MB 44.6 · 20 MB 58.7 · 65 MB **112.7** | — | — | `mem.open{6m,20m,65m}_foot_mb` [실측] |

- ★ **12-20 메모리(Release lite · 헤드리스 · `target/perf/opt-1220-mem2` · 눈금 ×1.02)** = `mem.login.idle_foot_mb` 51.4 → **43.4** · `mem.conn.idle_foot_mb` 35.5 → 35.4 · `mem.rows100k.settled` 53.1 → 52.4 · closed 39.0 → 37.4 · trimmed 36.5 → 35.8 · peak 91.6 → 90.9 MB. 원인 = 로그인 창(748×648 @2x = 행 5984 B)이 IOSurface 행 정렬(64 B)과 어긋나 쓰는 **중간 버퍼 staging 1496×1296×4 ≈ 7.75 MB**를 유휴 해제(`trim_idle`) · `resize`가 놓지 않았다(nexa-ui 57e9e44가 놓음 · 다음 프레임 나이 0) + 닫힌 탭 Intel 문서 캐시 · `clear_result`의 `row_order` 용량(2b4dde65). 로그인 51.0 − 접속 35.7 ≈ 접속 창 앞 장 7.75 + staging 7.75로 맞았다(협업 조사 · [추정] → 실측 −8.0 MB로 확인). 기준선 갱신 대기(사용자). Apple Silicon의 행 정렬은 미확인.
- **가장 큰 변동 몫은 데이터가 아니라 창 표면**이다 — 화면이 크게 바뀌는 순간 4장(79.3 MB)까지 늘었다가 몇 초 뒤 1장으로 돌아온다(IOSurface 유휴 해제 · D-133).
  - R4 ① 표면 풀 상한(2장) + 유휴 해제 앞당기기 → 정점 −40 MB [추정] ② 가려진 · 닫힌 창(로그인 · 보조 창)의 표면 즉시 회수 → 로그인 66 → 45 이하 [추정] ③ 부분 present(R7)면 전체 표면 교체가 줄어 풀이 덜 부푼다.
- **결과 데이터 = 셀당 ≈45 B**(22,377,790 B ÷ 50만 셀 [실측] · [기록] 셀당 32 B + 힙 문자열 · 26:87) → R9 세그먼트 안 열 지향(T-102 · D-486 보류): 숫자 열 8 B 고정 · 글 열 = 오프셋 4 B + 연속 바이트. 기대 = 절반 [추정] · 측정 조각 먼저(세그먼트 하나를 두 방식으로 채워 `mem.rows100k.settled.resultdata_mb` 비교).
- 누수: 6 MB 열기 · 닫기 ×8 = 2단계 기울기 0.025 MB/주기(창 미고정) · perf.sh full **0.275 MB/주기**(footprint 35.8 → 37.0 · 창 고정) [실측] — 두 값이 다르다 = **지켜볼 값**(기준선 허용 ±200 % · 다음 full에서 추세 확인).
- RSS는 닫은 뒤에도 +30 MB 남지만 footprint는 회수 = 재사용 가능 페이지 [추정] → **판정 = footprint**.

## 3. 정규 측정 흐름 — `scripts/perf.sh`

### 3-1. 사용

```
scripts/perf.sh --level quick     # 크기 · 기동 · 2 MB 열기 · 10만 행(조회 구간 + 메모리) · CLI wall · palette(12-05)
scripts/perf.sh --level full      # quick + 큰 파일(6 · 20 · 65 MB) · 누수 주기 · 빌드 시간(증분 · 시험 · clippy)
옵션: --no-build · --only <단계,…> · --update-baseline · --runs <N> · --out <폴더> · --lite-dir <폴더>(프로필 변형 비교) · --force · --visible(실제 창 · 12-04)
```

- ★ **기본 = 헤드리스(12-04 · 사용자 지적 "포커스가 이동해서 다른 작업을 할 수가 없어")**: 창을 띄우는 단계는 `NSQL_HEADLESS=1 NSQL_NO_ACTIVATE=1`로 돈다 — 화면에 창이 뜨지 않고 포커스를 가져가지 않는다. 실제 창 측정은 `--visible`일 때만(사용자가 자리를 비웠을 때 · 직접 요청). **헤드리스 값의 뜻 = "창 보임"이 아니라 "첫 프레임"** — 창 서버에 창을 올리는 비용이 빠지므로 실제 창 값과 직접 비교하지 않는다(기준선도 따로 · §3-2). 스크립트를 고친 뒤 확인은 바뀐 단계만 `--only` · 같은 측정을 다시 돌리기 전에 앞 결과로 답할 수 있는지 먼저 본다(61 §2-4).

- **단계**: release(Release lite + 같은 빌드의 SQLite cdylib · `target/lite`) → drivers(`scripts/lite-dev-drivers.sh`로 `NSQL_DRIVER_DIR` = 내려받기 없음) → prep(격리 `NSQL_HOME` = OS 임시 `nsql-perf-*` · **창 크기 고정 `window.main_size=1400,900`**) → size → startup → scenario → memory → cli → build(full만).
- **원칙**: 측정 대상 = 배포하는 판(Release lite · D-363) · `target/release`를 건드리지 않는다 · 입력 주입 0 · `NSQL_NO_ACTIVATE=1` · 실패해도 끝까지 · 다른 cargo/rustc가 돌면 시작 거부(`--force` = 결과에 표시) · 실서버 수치는 재지 않는다(네트워크 변동 · 익명화 — 필요하면 기존 `*-perf-all`을 env와 따로) · 끝나면 격리 홈 삭제(시험 자료 `target/perf/data`는 재사용).
- **산출**: `target/perf/<시각>/summary.txt`(첫 줄 = `REGRESS n · BETTER n · PASS n · NOISY n · NOBASE n · MISSING n`) + `metrics.tsv`(키 · 값 · 단위 · 반복 수 · 폭) + 원 로그 · 이력 `target/perf/history.tsv` · 종료 코드 = REGRESS 수(+ 실패 단계 수).

### 3-2. 기준선

- **기준선 두 파일(12-04 · f6545bd7)** = 헤드리스 `perf/baseline-macos.tsv`(기본 · 85 지표 · full · 새로 뜸: 기동 로그인 창 생성 294 · 첫 프레임 364 ms · 접속 290 · 371 ms · 유휴 65.9 / 35.8 MB · 10만 행 정점 93.3 · 안정 54.9 MB · `build.edit` bin_leaf 8.1 · i18n 9.3 · i18n_add 32.0 s · 눈금 56,638 µs) · 실제 창 `perf/baseline-macos-visible.tsv`(`--visible` · 종전 79 지표 + 크기 8 갱신분을 이름만 바꾼 것 — 시간 · 메모리는 12-03 새벽 값 그대로 · 다시 뜨려면 `--visible` · 사용자가 자리를 비웠을 때) · 헤드리스 판 `size.*` 8줄 = 12-19 갱신(f284e6f8 · 아래 12-19 아침 줄).
- `perf/baseline-<os>.tsv`(저장소 · 지금 macOS만) — 칸 = 키 · 값 · 단위 · 허용(%) · 방향(`lower` · `higher` · `info`) · 판 · 커밋 · 날짜.
- ★ **12-05(d7d7a10e)** = `--only`로 일부 단계만 돌려도 **요청한 단계의 빠진 지표는 MISSING으로 잡는다**(`stage_of_key` · 종전 = `build.edit.i18n_add_s`가 탐침 실패로 빠졌는데 MISSING 0) · 같은 실행의 REGRESS 1 = `cli.version_wall_min_ms` 7.3 → 8.6 · 8.7 ms(+18~19 %) → 직접 대조(셸 없이 200회씩 두 번 · 지금 실행 파일 대 12-04 · 12-03 판) 최솟값 = 지금 8.00 · 6.77 / 12-04 6.67 · 6.47 / 12-03 6.63 · 6.66 ms = 뒤섞임 → **잡음으로 판단**(8 ms짜리 측정에 ±15 %는 좁다 · 허용 편차 또는 반복 수 조정 = T-545 · 기준선은 손대지 않음).
- ✅ **사용자 결정 12-05 D-583** = ② 새 지표 여섯 등록(`palette.open_build_ms` 24.68 · `palette.reopen_ms` 4.06 · `palette.key_extend_ms` 5.29 · `palette.key_fresh_ms` 8.00 · `palette.candidates` 20003 = palette-1~3 중앙값 · `build.edit.i18n_area_add_s` 12.2 s = build-2 · 반영 = 개발 · 세 번 사이 편차가 허용 15 %보다 커서 거짓 REGRESS 가능 → 나면 허용 폭을 다시 여쭘) · ⑦ `cli.version_wall_min_ms` 허용 **30 %**(기준 값 7.3 ms 그대로 · `perf.sh`가 기준선을 다시 쓸 때도 30 유지 = 개발) · **반영 = 19a78a68**(`perf/baseline-macos.tsv` 여섯 줄 + `tol_of` 키별 예외 · check-3os --quick ✓).
- ★ **12-06 quick(개발 · 헤드리스 · macOS · acaa9776 = 구조 편집기 2단계 S-0~S-6 뒤 · 사용자 지시 "용량 · 성능 · 속도 · 반응속도 최적화 점검" · `target/perf/20261206-142231`)** = REGRESS 1 · BETTER 1 · PASS 22 · 눈금 ×1.05 · REGRESS = `palette.key_extend_ms` 6.44(기준 5.29 · +21.7 %) → 그 단계만 다시 재니 5.60(+5.9 % · PASS · `target/perf/20261206-143235`) = **흔들림**(팔레트 코드 무변경 · 12-05 세 번의 범위 4.55~5.88과 같은 종류) · BETTER = `palette.reopen_ms` 3.06(−24.6 %) · `size.gui_bytes` 24,232,328(+1.4 % · 허용 ±2 %의 대부분 = 구조 편집기 2단계 구간 · 크레이트별 분해 안 함) · `size.cli_bytes` 10,450,424(+1.0 %) · 기동 첫 프레임 min 358 ms(−1.6 %) · 유휴 65.9 / 35.8 MB(0 %) · 10만 행 settled 54.5 MB(−0.7 %) · `query.100k.total_ms` 112.0(+14.2 % · INFO · 조회 경로 무변경) · 기동 바닥 +158 ms(헤드리스 참고) · **기준선 갱신 안 함(사용자 확인 대기)** · full(빌드 시간 · 큰 파일)은 안 잼 · 54454051(SQLite 뷰 이름 변경)은 측정 뒤 커밋이라 수치에 없음 · [journal 12-06 §16](journal/2026-12-06.md).
- ★ **12-06 릴리스 게이트 quick(개발 · `target/perf/20261206-180853` · 6bc26664)** = REGRESS 1 = `cli.version_wall_min_ms` 9.5(기준 7.3 · +30.1 % · 눈금 ×1.08) · PASS 23 · `size.gui_bytes` 24,240,544(+1.5 %) · `size.cli_bytes` 10,450,424(+1.0 %) → cli 단계만 다시 2회 = `-182006` version 9.5 NOISY(눈금 ×1.13) · `sqlite.200` 14.3 PASS / 그다음(45초 쉼 · 눈금 ×1.01) = version 8.7 PASS · `cli.sqlite.200_min` 17.5 REGRESS(+23.2 %) — **같은 실행 파일로 지표가 번갈아 통과 = ms 단위 흔들림으로 판정하고 진행**(개발 판단 · 사용자에 보고) · 기준선 불변 · CLI ms 지표의 허용 폭 · 반복 수 = T-545.
- ★ **12-07 릴리스 게이트 quick(개발 · `target/perf/20261207-005258` · a93fcdba · v0.13.0 · 눈금 ×1.01)** = REGRESS 1 = `palette.key_fresh_ms` 9.21(기준 8.00 · +15.1 % · 허용 ±15 %) · BETTER 1 · PASS 22 · `size.gui_bytes` 24,285,760(+1.6 %) · `size.cli_bytes` 10,454,536(+1.1 %) → palette 단계만 다시 = 7.03 PASS(눈금 ×1.20 · reopen NOISY) · 12-06 낮 값 8.20 · 6.23 → 흔들림 판정(AI 파일 도구 변경은 팔레트 경로 불변) · 기준선 불변 · [journal 12-07 §3](journal/2026-12-07.md).
- ★ **12-09 릴리스 게이트 quick(개발 · `target/perf/20261209-011745` · v0.13.2 · 눈금 ×1.03)** = REGRESS 2 = `palette.key_extend_ms` 6.21(기준 5.29 · +17.4 %) · `cli.version_wall_min_ms` 11.0(기준 7.3 · +50.7 %) → 두 단계만 다시(`-012854` · 눈금 ×1.10) = 5.62 PASS · 9.2 PASS = 흔들림 판정 · 기준선 불변 · `size.gui_bytes` 24,314,472(**+1.8 %** · 허용 ±2 %에 근접 = 다음 판에서 넘을 수 있음) · `size.cli_bytes` 10,462,744(+1.2 %) · 설치본 v0.13.1 대비 +0.05~0.12 % · [journal 12-09 §4](journal/2026-12-09.md).
- ★ **12-19 릴리스 게이트 quick(개발 · `target/perf/rel-0140` · 재측 `rel-0140b` · v0.14.0 · 눈금 ×1.15 · ×1.25)** = REGRESS 1 = `size.gui_bytes` 24,478,232(**+2.5 %** · 허용 ±2 % 초과 · 12-09 +1.8 %에서 예고한 대로 · 게이트 때 기준선 불변 → 아래 줄 = 사용자 승인으로 갱신) · 시간 지표 전부 NOISY(재측도 같음 · 같은 조건에서 설치된 0.13.2의 `nsql --version` min 12.1 ms 대 새 판 12.7 ms = 기계 상태 · 시간 후퇴 여부는 판정 못 함) · `mem.login.idle_foot_mb` 51.0(BETTER −22.6 % = T-549 표면 회수) · **설치본(0.13.2 → 0.14.0)** = msi 15,691,776 → 15,749,120(+0.37 %) · deb 15,233,902 → 15,274,898(+0.27 %) · rpm 18,695,718 → 18,759,467(+0.34 %) · pkg 34,004,356 → 34,122,295(+0.35 %) · dmg 37,208,812 → 37,341,491(+0.36 %) · [journal 12-19 §3](journal/2026-12-19.md).
- ★ **12-20 밤 릴리스 게이트 quick(개발 · `target/perf/rel-0141` · 재측 `rel-0141b` · v0.14.1 · 눈금 ×1.10 · ×1.00)** = REGRESS 3(`open.2m.fill_ms` +55 % · `palette.key_extend_ms` +26 % · `cli.version_wall_min_ms` +55 %) → 세 단계 재측 REGRESS 0 = 흔들림 · 기준선 불변(3a430e19 = 사용자 요청으로 직전 갱신) · `start.login.paint_min_ms` 312(기준선 364 · −14.3 % PASS) · `over_floor` 111 · `mem.login.idle_foot` 43.9 · **설치본(0.14.0 → 0.14.1)** = pkg 34,122,295 → 24,896,775(−27.0 %) · dmg 37,341,491 → 27,274,538(−27.0 % · ULMO · `hdiutil verify` VALID) · deb 15,274,898 → 11,326,796(−25.8 %) · rpm 18,759,467 → 11,341,669(−39.5 %) · msi 15,749,120 → 15,450,112(−1.9 %) · [journal 12-20 §7](journal/2026-12-20.md).
- ★ **01-01 릴리스 게이트 quick(협업 · `target/perf/20270101-180116` · v0.16.1 · 눈금 ×0.92)** = REGRESS 8(메모리 여섯 = 12-31 과 같은 값대 `mem.login.idle_foot_mb` 21.5 · `mem.conn.idle_foot_mb` 17.6 · `mem.open2m_foot_mb` 28.4 · `mem.rows100k.before/settled/trimmed_mb` 17.7 · 47.0 · 18.8 + `start.conn.appwin_min_ms` 54 → 71 · `start.conn.paint_min_ms` 80 → 101) · PASS 17 · NOBASE 3 — `env.win_scale_x100` 150(기준선 100) = 12-31 과 같은 환경 차 → 판정 불가로 적고 진행(12-31 사용자 결정 적용) · 기준선 불변 · 시작 시간 둘이 환경 탓인지는 배율 100 % 에서 다시 재야 안다(미확인) · [journal 12-29 §69](journal/2026-12-29.md)
- ★ **12-31 릴리스 게이트 quick(협업 · `target/perf/20261231-145424` · 재측 `20261231-152634`(`--only memory`) · v0.16.0 · 눈금 ×1.21 · ×1.23)** = REGRESS 6 = 전부 메모리(`mem.login.idle_foot_mb` 13.0 → 21.4 · `mem.conn.idle_foot_mb` 11.4 → 17.6 · `mem.open2m_foot_mb` 21.8 → 28.1 · `mem.rows100k.before/settled/trimmed_mb` 11.6 → 17.8 · 40.8 → 47.3 · 12.5 → 18.8) · NOISY 2 · PASS 17 · NOBASE 3(`type.2m.*`) — **코드 후퇴가 아니라 측정 환경**: `env.win_scale_x100` 150(기준선 100) → `surfaces_mb` 4.8 → 10.8(1.5² 배 = +6.0 MB) · `resultdata_mb` 21.3 그대로 · 사용자 결정 = "환경 차로 판정 불가로 적고 진행" · 기준선 불변 · 규칙 = 기준선과 견주려면 배율 100 % 화면에서 잰다(헤드리스 포함) · [journal 12-29 §62](journal/2026-12-29.md)
- ★ **12-19 아침 크기 기준선 갱신(사용자 승인 · f284e6f8 · `perf.sh --level quick --only size --update-baseline` · `target/perf/rel-0140-size` · REGRESS 0 · PASS 2 · 눈금 ×1.00)** = `perf/baseline-macos.tsv`의 `size.*` 8줄만(기록 커밋 칸 ced3b5e2 · 2026-12-19) — `size.gui_bytes` 23,891,760 → **24,478,240**(+2.5 %) · `size.gui.text_bytes` 18,528,275 → 19,004,163 · `const` 4,137,974 → 4,210,896 · `unwind` 1,082,280 → 1,118,248 / `size.cli_bytes` 10,343,736 → **10,503,760**(+1.5 %) · `size.cli.text_bytes` 7,888,995 → 7,989,891 · `const` 1,901,302 → 1,950,570 · `unwind` 459,080 → 469,908 · 사유 = 0.13.2 뒤 71커밋의 기능 추가분 · 시간 · 메모리 · `env.*` 줄은 12-04(0410143d) 그대로(재측 대기) · ⚠ `--only`로 갱신해도 늘 재는 `env.*` 5줄과 머리 주석이 이번 값으로 바뀌어 개발이 되돌림 = T-545 보완 후보 · [journal 12-19 §4](journal/2026-12-19.md).
- ★ **12-20 새벽 최종 대조(개발 · `target/perf/opt-1220-final` · full에서 build 단계만 뺌 · 0ff81006 상당 · 눈금 ×1.00)** = REGRESS 0 · BETTER 3 · PASS 28 · `start.login.paint_min` 365(기준선 364) · cpu3s 440(430) · `start.conn.paint` 346(371) · cpu3s 410(420) · `palette.key_extend` 5.31 · `key_fresh` 8.12 · `open_build` 26.06 · `reopen` 3.44(BETTER) · `query.100k.frame_max` 66.28 · `cli.sqlite.100k_wall_min` 616.9(+6.9 %) · `cli.version` 9.3(+27.4 % · 허용 30 % 안쪽 끝 · 기계 · OS 몫 [추정]) · `mem.login.idle_foot` 43.6 · `mem.rows100k.settled` 55.2 · `size.gui` 24,187,424 → **12-19 NOISY 유보 풀림 = 시간 후퇴 없음**(T-545 ②) · 기준선은 갱신하지 않음(대기 = `size.gui_bytes` · `mem.login.idle_foot_mb` · 원하면 시간 지표도 ×1.00 값으로 · 사용자) · ⚠ 측정 취약점 = 10만 행 단계의 조회 전 덤프(기동 +3.0 s)가 유휴 해제(마지막 그리기 +1.5 s)보다 앞서면 before_mb가 표면 3장 값(75.2)으로 잡힘(빌드 직후 첫 실행 · 고부하 때) → T-545 · [journal 12-20 §3](journal/2026-12-20.md).
- ★ **12-20 아침 헤드리스 다듬은 판(개발 · `target/perf/opt-1220-final3` · ecf5713b · d91d482e · 눈금 ×1.01)** = REGRESS 0 · BETTER 4 · PASS 24 · `start.login.paint_min` 378(바닥 223 대비 +155) · cpu3s 400 · `start.conn.paint` 397 · cpu3s 410 · `palette.key_extend` 5.44 · `key_fresh` 7.56 · **`query.100k.frame_max` 37.17**(기준선 64.31 · 헤드리스 중복 그리기 제거 몫 = 기준선 갱신 대상) · `mem.login.idle_foot` 43.6 · `mem.rows100k.before` 35.4(시각표 +2 s 뒤 · 표면 엇갈림 해소) · settled 51.2 · 사이에 b51216bb만 든 판은 기동 첫 그리기가 60 ms 늦어 `start.login.paint_min` 424~425 → ecf5713b로 되돌림 · 기준선 갱신 대기 = `size.gui_bytes` · `mem.login.idle_foot_mb` · `query.100k.frame_max_ms`(원하면 시간 지표 전부 ×1.00 값으로 · 사용자).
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
7. **창이 생기는 모니터를 고정한다(12-04 [실측] · 원인 확정 · 구현됨 f6545bd7)**: 12-03 저녁 같은 판의 메모리가 실행마다 갈렸다(`mem.open2m_foot_mb` 84.2 → 109.6 → 36.1 · `rows100k.peak` 91.5 → 116.4 → 53.9 MB). ~~화면 상태(잠금 · 화면 꺼짐 · 다른 Space) 탓으로 [추정]~~ — **틀렸다**. 원인 = 모니터 2대(4096×2560 배율 2 · 2048×1280 배율 1)에서 새 창이 그때 쓰던 모니터에 생겨 Surfaces가 20,160,000 B(2800×1800×4) ↔ 5,040,000 B(1400×900×4)로 갈린 것(배율 1 = before 26.0 · peak 53.0 · settled 43.3 MB · 배율 2 = 35.9 · 93.4 · 55.0). 조치 = perf.sh prep이 모니터 목록(`NSQL_TRACE_WINDOW`)을 읽어 **배율이 가장 큰 모니터 중 맨 왼쪽**에 `window.monitor`로 고정 + 지표 `env.monitor_count` · `env.win_scale_x100`. 고정 뒤 두 번 = before 36.8 / 35.9 · peak 94.8 / 94.3 · settled 56.4 / 55.8 MB(±1 %).
8. **헤드리스 재현성(12-04 [실측] · 같은 판 두 번)**: 기동 로그인 창 생성 285 / 283 · 첫 프레임 354 / 351 ms · 접속 292 / 282 · 374 / 363 ms · 유휴 66.1 / 65.9 · 35.9 / 35.6 MB · 조회 fetch 98.2 / 100.4 ms · CLI 10만 행 min 602 / 625 ms.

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
| 팔레트(12-05 · T-560 · quick · full) | `palette.{open_build,reopen,key_extend,key_fresh}_ms`(파일 2만 개 프로젝트 + 2 MB 문서 · Go to Anything 네 번 열고 한 글자씩 · 앱의 `NSQL_TRACE_PALETTE=1` 계측) · `palette.candidates`(info) | ms · lower |
| 장식 따라가기(12-28 · T-166 · quick · full) | `deco.sync_5k_us`(5,000줄 문서 · 범위 5,000개를 자체 시험 명령 `editor.deco.seed`로 얹고 맨 앞에 한 글자 넣은 직후의 sync · `editor.deco.bench` 9회 × 2의 min · 목표 ≤ 200 · 첫 값 7.9 = Windows 12-28 · 기준선 미등록) · `deco.spans` · `deco.count_only_us`(info) | µs · lower |
| CLI | `cli.sqlite.{100k,200}_wall_min_ms` · `cli.version_wall_min_ms` | ms · lower |
| 누수 | `mem.leak.open6m_mb_per_cycle` | MB/cycle · lower |
| 빌드(full) | `build.incr.{bin_leaf,i18n,settings,core,nexa_ctl}_s` · `build.edit.{bin_leaf,i18n,i18n_add,i18n_area_add}_s` · `build.{test_norun,clippy_tests}_s` | s · lower · `i18n_add` = b74b799f 추가 · 기준선 없음(NOBASE · 갱신 = 사용자 확인 뒤) |
| 환경 | `env.display_retina` · `env.load1_x100`(macOS) · `env.cpu_busy_pct`(Windows) · `env.calib_cpu_us` | info |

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

### 3-7. Windows 부품(12-26 · T-545 ③)

`scripts/perf.sh`가 Windows(Git Bash)에서도 같은 명령 · 같은 지표 키로 돈다. OS마다 다른 조각은 이름이 같은 함수로 나눴다 = `scripts/mac-common.sh` ↔ `scripts/win-common.sh`(+ 조회기 `scripts/lib/win-proc.py`). 기동 · 누수 스크립트(`mac-startup.sh` · `mac-leak.sh`)는 이름만 mac이고 두 OS가 함께 쓴다.

| 지표 | Windows에서 무엇을 재는가 | macOS와 다른 점 |
|---|---|---|
| `mem.*_foot_mb` · `mem.rows100k.*_mb` | **Private Bytes** — 앱의 `mem.dump` footprint와 같은 정의(`memstat.rs`) | 작업 관리자의 "메모리"(개인 작업 집합)보다 조금 크다(10만 행 안정 때 40.7 대 38.6 MB) |
| `*_rss_mb` | 워킹 셋 | 같은 뜻 |
| `start.*.cpu3s_*` | 커널 + 사용자 시간 | OS 눈금 15.6 ms = 한 눈금이 10 %를 넘는다 |
| `size.*.{text,const,unwind}_bytes` | PE 섹션 `.text` · `.rdata` · `.pdata` | 되감기 자료 일부(`.xdata`)가 `.rdata`에 합쳐져 `const`에 든다 |
| `env.cpu_busy_pct` | 재기 직전 2초의 전체 CPU 사용률 | macOS의 `env.load1_x100` 자리(Windows에는 부하 평균이 없다) |

- **안 나오는 지표** = `env.display_retina` · `env.load1_x100`(대응하는 값이 없음) · `start.phase.{app,event_loop,theme}_ms`(10 ms 미만 구간은 싣지 않는 기존 규칙).
- **OS끼리 값을 견주지 않는다**: 화면 배율(여기 1 · macOS 기준선 2) · 메모리 정의 · CPU가 모두 다르다. 후퇴 판정은 같은 OS의 기준선으로만.
- **반복 수(Windows)** = 기동 15회 · 7~15 ms짜리 CLI 60회 · 눈금 25회 × 2. 성능 · 효율 코어가 섞인 CPU라 macOS 횟수로는 최솟값이 모이지 않았다(기동 첫 프레임 5회 = 75 ↔ 92 ms · 15회 = 89 ↔ 94 ms · `nsql --version` 10회 = 7.2 ↔ 9.8 ms).
- **허용 폭(Windows · ✅ 확정 = 사용자 12-28 · D-610 ②)** = 기동 시간 ±25 % · CPU 시간 ±40 % · 팔레트와 `query.100k.frame_max_ms` ±50 % · `open.2m.fill_ms` ±100 % · `cli.sqlite.200` ±30 % · 나머지는 공통값. 같은 판을 되풀이해 잰 폭에서 정했다. **폭 안의 후퇴(예: 팔레트 1.4배)는 잡지 못한다** — 좁히려면 한 번만 재는 단계를 되풀이하게 고쳐야 한다. → **12-28: `palette.open_build_ms`는 앱 5번 기동의 가장 빠른 값으로 판정한다**(D-610 ③ · `PERF_PALETTE_RUNS` · 8번 기동 실측 = 17.6 · 11.4 · 11.6 · 11.5 · 16.6 · 22.0 · 16.4 · 10.5 ms → 가장 빠른 값 3회 11.4 · 5회 11.4 · 8회 10.5 · 기준선 값 11.25는 한 번 잰 값이라 갱신 = 사용자 확인 뒤).

**첫 기준선** `perf/baseline-windows.tsv` = 70 지표 · quick · 헤드리스 · Windows 10 22H2(19045) · i5-1235U(12 스레드) · 화면 1대 배율 1 · Release lite 1dd49eb6 · 2026-12-26.

| 지표 | 기준선 | 대조 1 | 대조 2 |
|---|---|---|---|
| `size.gui_bytes` / `size.cli_bytes` | 30,239,232 / 12,487,168 | 같음 | 같음 |
| `start.login.paint_min_ms` / `start.conn.paint_min_ms` | 79 / 80 | 88 / 80 | 80 / 75 |
| `start.floor.paint_min_ms`(빈 창) / `over_floor` | 14 / 65 | 17 / 71 | 16 / 64 |
| `mem.login.idle_foot_mb` / `mem.conn.idle_foot_mb` | 13.0 / 11.4 | 13.0 / 11.4 | 13.0 / 11.4 |
| `mem.open2m_foot_mb` | 21.8 | 21.7 | 21.8 |
| `mem.rows100k` 전 / 안정 / 줄인 뒤 | 11.6 / 40.8 / 12.5 | 11.6 / 40.8 / 12.6 | 11.5 / 40.7 / 12.4 |
| `query.100k.fetch_ms`(참고) | 47.1 | 51.6 | 53.4 |
| `cli.sqlite.100k_wall_min_ms` / `cli.version_wall_min_ms` | 314.3 / 8.2 | 286.3 / 7.1 | 286.2 / 6.7 |
| 눈금 `env.calib_cpu_us` | 35,846 | ×0.95 | ×0.93 |

- 대조 두 번 = REGRESS 0 · NOISY 0(`target/perf/win-b0` · `win-b1` · `win-b2`). `palette.*`만 다시 쟀다(`win-pal`): 첫 값 `open_build` 36.7 ms가 다른 실행(11~22 ms)과 동떨어져 느려져도 못 잡게 되므로 11.25 ms로 바꿨다 · 대조 `win-pal2` PASS.
- **아직 안 잰 것** = `--level full`(큰 파일 · 누수 · 빌드 시간) · 실제 창(`--visible`) · 배율이 1보다 큰 화면 · 고친 뒤의 macOS 실행(`bash -n`과 분기 읽기로만 확인).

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

- ★ **12-06 다시 분해(개발 · cargo-bloat `--crates` · lite · GUI · mac x86_64 · 54454051 · `.text` 17.9 MiB · 위 표 = 12-03 7ee16fa8 · 중간안 프로필 전)** = `nexa_sql` 6.6 MiB(36.7 %) · std 2.5 · [Unknown] 1.9 · `parquet` 0.98 · `nexa_ctl` 0.72 · `aws_lc_sys` 0.68 · `nsql_script` 0.53 · `rust_xlsxwriter` 0.48 · `nsql_catalog` 0.44 · `wasmi` 0.43 · `nsql_io` 0.40 · `regex_automata` 0.34 · `rustls` 0.32 · `nsql_run` 0.30 · `rustybuzz` 0.20 · `wasmparser` 0.20 · `nsql_i18n` 0.18 (`wast`는 목록에 없음 = `wat` 끄기 12-04) → 본체 6.4 → 6.6 MiB(+0.2 MiB)가 12-04 기준선 대비 GUI +340 KB(perf 12-06 +1.4 %)의 대부분으로 **[추정]**(구조 편집기 2단계 · 같은 조건의 12-04 분해가 없어 정확한 몫은 못 가름) · ⚠ **주의** = cargo-bloat가 `target/lite/release`를 자기 설정(기호 포함 · 27.4 MiB)으로 다시 빌드한다 → 그 뒤 첫 `perf.sh`는 **`--no-build` 없이** 돌려야 한다(그대로 쓰면 크기 지표가 틀림).
- [기록] v0.10.2 → v0.11.0 설치본 +10.3~16.0 %(unwind D-567 + 구조 편집기 · 몫은 가르지 못함) · v0.11.1 +0.04~0.12 % · v0.13.2 → v0.14.0 +0.27~0.37 %(12-19) · **v0.14.0 → v0.14.1 pkg · dmg −27.0 % · deb −25.8 % · rpm −39.5 % · msi −1.9 %**(설치본 압축 §4-4 · 12-20). · v0.15.2 → v0.16.0 msi +1.32 % · pkg +1.19 % · deb +1.11 % · rpm +1.04 % · dmg −0.27 %(12-31). · v0.16.0 → v0.16.1 msi +0.03 % · pkg +0.05 % · deb +0.01 % · rpm +0.06 % · dmg +1.08 %(01-01).
- [기록] Linux unwind GUI 31.99 MB(11-28) > DR-17 "바이너리 ≤ 30 MB" — strip 여부 미확인 → 같은 HEAD로 Linux 재측(§6 남은 일).
- mac에서 unwind 표 자체는 0.95 MB — Linux 증가분 2.64 MB와의 차이는 착지 패드 코드 몫으로 [추정].

### 4-2. 손잡이(효과 큰 순 · S1 · S2 = [실측 12-03 변형 측정 · §4-2-a] · 나머지 [추정])

| # | 손잡이 | 기대 | 위험 · 걸림돌 | 번복되는 결정 |
|---|---|---|---|---|
| S1 | wasmi `wat` 피처 끄기(wasmi 기본 기능 끔 · std만) | **GUI −605 KB(−2.1 %) · CLI 0 [실측]**(추정 −0.5 MB) | 기능 영향 = .wat 글 형식 플러그인 로드 불가(바이너리 .wasm만) · 속도 BETTER 1 · PASS 19 | D-336a(보류 → 실행) |
| S2 ✅ | **적용됨(c6caf36e · D-578 · §4-2-c)** = 중간안 mid-s(뜨거운 길만 3 · 나머지 s · 변형 측정 = §4-2-b) · 앞선 후보 cold-s(차가운 의존 31개만 s · §4-2-a)를 대체 | **GUI −3.95 MB(−14.0 %) · CLI −3.10 MB(−23.2 %) [실측 · strip 뒤 값]**(cold-s −1.60 · −1.12 MB · 착수 전 추정 −3~5 MB) | full 수준 속도 = 대조군 두 번의 흔들림 안 · REGRESS 0 · 적용 조각에서 Cargo.toml 정식 프로필 + strip 확인 + full · 71 A~G 다시 재기 | D-332 |
| S3 | TLS 공급자 aws-lc-rs → ring | **GUI −688,016 B(−2.9 %) · CLI −692,120 B(−6.7 %) [실측 12-04 변형 · nsql-net만 · §4-2-d]** · 깨끗한 lite 빌드 ≈−130 s [추정] · 채택 = 사용자 결정 대기 · (12-03 추정) −1.2 MB [추정] · 깨끗한 빌드에서 aws-lc 빌드 스크립트 153 s 제거(ring도 C/asm 빌드가 있어 순감은 그보다 작음 [추정]) | 드라이버 확장과 같은 스택(D-348) · 알고리즘 범위 · lite에서 TLS를 실제로 쓰는 곳 확인이 먼저 | D-348 · D-331 |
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
- **남음** = ~~docs/71 A~G~~(✓ 12-04: A · B · C · E = 12-03 밤 perf.sh full 통과 · 정규식 엔진(새 프로필 s) A/B `nsql grep` 큰 파일 4개 = 문자열 1,635 대 1,649 ms · 정규식 `UPDATE…SET` 785~793 대 761~812 · 대소문자 무시 묶음 400~409 대 394~402 = ±4 % 안 · F 벤치(bench_editor · bench_undo = nexa-ui 작업공간 프로필 · bench_vars = nsql-run 3)는 이번 변경과 무관해 생략 · D 향상 모드 미실시) · ~~Windows · Linux 크기(다음 릴리스 CI 산출물)~~(✓ 12-06 v0.12.0 설치본 v0.11.1 대비 = msi 17,530,880 → 15,667,200(−10.6 %) · deb 17,019,148 → 15,203,104(−10.7 %) · rpm 21,125,096 → 18,651,486(−11.7 %) · pkg 38,530,003 → 33,930,590(−11.9 %) · dmg 42,782,409 → 36,563,699(−14.5 %) · 앱 노트 "Installers are about 11-15 % smaller than 0.11.1" · [journal 12-06 §20](journal/2026-12-06.md)) · ~~드라이버 디코드(외부 의존 s) 실측~~(✓ 12-04 — 확장 드라이버 cdylib 새 프로필 대 이전 프로필(전부 3) · 로컬 컨테이너 20만 행 × 6열 `nsql run` wall min: PG 2172 · 2088 / 2187 · 2158 · MySQL 2010 · 2040 / 1957 · 2047 · MariaDB 1736 · 1784 / 1785 · 1748 · SQL Server 3562 · 3552 / 3563 · 3559 ms = ±3 % 안 · 드라이버 파일 pg −33.9 % · mysql −30.1 % · mssql −8.3 % · 한계 = wall에 서버 · 전송 · 출력 포함(디코드 단독 벤치 없음) · Oracle · ODBC · Db2 · ClickHouse · DuckDB 미측정 · journal 12-04 §1) · 본체 s 재측정 후보. 다음 릴리스부터 3-OS 배포 판에 반영.

#### 4-2-d. TLS 공급자 ring 변형(T-551 · S3 · 12-04 [실측] 01:5x · Release lite · `target/var` · main 반영 없음)

변경 = nsql-net만 aws-lc-rs → ring(Cargo features 1줄 + `default_provider` 1줄).

- **크기** = GUI 23,891,760 → 23,203,744 B(−688,016 · −2.9 %) · CLI 10,343,736 → 9,651,616 B(−692,120 · −6.7 %) · 기호 제거 정상. 12-03 추정(−1.2 MB)보다 작은 까닭 = 새 프로필(D-578)에서 TLS 스택이 이미 s.
- **빌드**(`cargo --timings`) = ring 계 ≈24 s(build-script 실행 13.7 + 컴파일 8.3 + 2.1) 대 aws-lc-sys 153 s(12-03 실측) → 깨끗한 lite 빌드 ≈−130 s [추정 · 직접 대조 아님].
- **동작** = `nsql driver search pg --refresh` = 색인 HTTPS 내려받기 ✓(fetched · 0.1.19 표시).
- **한계 · 주의**: (a) lite 앱에서 TLS는 nsql-net뿐이라 앱 설치본은 이 한 곳으로 끝난다 (b) 드라이버 확장(pg · mysql · mssql · oracle-thin)은 각자 aws-lc-rs를 품는다 → 개발(full) 빌드는 드라이버까지 같이 바꾸지 않으면 두 스택이 함께 컴파일돼 오히려 +24 s(D-348 "TLS 스택 하나" 원칙과 충돌) (c) 프록시 CONNECT · 라이선스 서버 · Windows · Linux 미확인.
- **채택 = 사용자 결정 대기**(D-331 보류 · D-348).

#### 4-2-e. `.wat` 지연 로딩 실증(T-557 · 12-04 [실측] 01:1x · 스크래치패드 · 저장소 밖 · 구현 미착수)

사용자 12-03 "외부 라이브러리 형태로 필요할 때 로딩되는 방식은 가능한지 확인"(D-579 ①)의 답 = **가능**.

- **방법** = `wat` 1.261 크레이트를 `wasm32-unknown-unknown` cdylib로(opt-level z · fat LTO · panic abort · strip) → **`wat2wasm.wasm` 670,355 B(gzip 203,075 B) · import 0개**.
- **실행** = 앱과 같은 wasmi 1.1(std만)로 로드 6.2 ms · `.wat` 43,018 B(함수 400개) → `.wasm` 8,144 B 변환 75.9 ms · 결과 모듈 로드 ✓(export 401) · 잘못된 글 = 오류 글 반환 0.3 ms.
- **호출 규약(실증용)** = `alloc(len)` → ptr · `convert(ptr, len)` → `(ptr << 32 | len)` · 첫 바이트 0 = 성공.
- **네이티브 cdylib(드라이버식 · OS × 아키텍처별 빌드 · 서명)보다 단순** — 3-OS 파일 하나 · 기존 WASM 실행기 재사용 · 샌드박스(연료 · 메모리 상한) 그대로.
- **남는 결정(사용자 대기)** = 모듈을 둘 자리(설치본 동봉 670 KB = 실행 파일 밖이라 실행 파일 크기는 줄어든 채 · 또는 확장 패키지로 필요할 때 내려받기) · 서명(확장 패키지 규칙 그대로) · 누가 빌드하나(CI에 wasm32 대상 추가).

### 4-4. 설치본 압축(12-20 · 0ff81006 · `packaging/*` 주석이 이 절을 가리킨다)

설치본 = 실행 파일을 담는 그릇이라 그릇의 압축만 바꿔도 내려받기 크기가 준다(실행 파일 · 설치 뒤 크기는 그대로).

| 형식 | 종전 | 바꾼 것 | v0.14.0 자산 → 다시 포장 | 확인 |
|---|---|---|---|---|
| pkg | 기본 압축 | `productbuild --compression latest --min-os-version 11.0`(최소 OS = Info.plist `LSMinimumSystemVersion` 11.0) | 34,122,295 → **25,492,993 B**(−25.3 %) | 스크립트 실행 값(macOS 26) · **macOS 11 실기 설치 미확인** |
| dmg | UDZO(zlib) | **ULMO**(LZMA · 10.15+에서 열림) | 37,341,491 → **27,844,322 B**(−25.4 %) | 스크립트 실행 값 |
| deb | dpkg-deb 기본(Ubuntu = zstd) | **xz -9**(`-Zxz -z9` · 옛 Debian dpkg < 1.21.18도 읽음) | 15,274,898 → **11,618,408 B**(−23.9 %) | 12-20 아침 같은 컨테이너에서 `dpkg-deb -Zxz -z9 -Sextreme` 실제 포장(앞 값 11,615,208 = data.tar만 다시 누른 값) → 릴리스 워크플로에서 한 번 더 |
| rpm | gzip 페이로드 | **xz 9**(`_binary_payload w9.xzdio`) | 18,759,467 → **11,626,225 B**(−38.0 %) | 12-20 아침 Docker 일회용 컨테이너(Debian · v0.14.0 deb 파일 트리 + 저장소 spec)에서 `rpmbuild` 실제 포장 · `PAYLOADCOMPRESSOR` = `xz 9` · 파일 목록 정상 → 릴리스 워크플로(cargo-zigbuild 러너)에서 한 번 더 |
| msi | 이미 high | 그대로 | 15,749,120 B | — |

- **v0.14.1 CI 실측**(release.yml 50640466455 · 실제 자산 · v0.14.0 대비) = pkg 34,122,295 → 24,896,775(−27.0 %) · dmg 37,341,491 → 27,274,538(−27.0 % · ULMO · `hdiutil verify` VALID) · deb 15,274,898 → 11,326,796(−25.8 %) · rpm 18,759,467 → 11,341,669(−39.5 %) · msi 15,749,120 → 15,450,112(−1.9 %) — 다시 포장 값보다 조금 더 줄었다(차이 = v0.14.1 본체 변경 몫으로 추정 · 가르지 않음) · deb · rpm = 릴리스 워크플로 실제 포장 확인 끝 · pkg = Distribution `os-version min` 11.0 · **macOS 11 실기 설치는 여전히 미확인**.
- 실행 파일 크기(`size.*`)와는 별개 지표 — 설치본 크기는 129 §5-1의 릴리스별 줄과 릴리스 노트에서 본다.
- 함께 본 것 = 의존 기능 훑기(큰 것 없음 · regex unicode 표 · zip의 zopfli는 상위 크레이트 기능이라 못 뺌).

#### 4-2-f. 본체까지 크기 우선 변형(12-20 [실측] · `target/perf/opt-1220-var-s` · 눈금 ×0.99 · 미적용 · 사용자 선택지)

- **꼴** = `[profile.release]` 기본 `opt-level="s"` + 뜨거운 것만 3(nexa-gfx · nexa-ctl · nexa-font · libsqlite3-sys · memchr · nsql-abi · nsql-core · nsql-run · nsql-script · nsql-search · nsql-drivers · nsql-driver-sqlite · nsql-driver-oracle · nsql-driver-dyn) · strip 정상(nsyms 384).
- **크기** = `size.gui_bytes` 24,187,424 → **21,508,232 B(−2,679,192 · −11.1 %)** · `size.cli_bytes` 10,503,760 → 9,950,496(−5.3 %).
- **대가**(같은 기계 상태의 대조 `opt-1220-final` 대비) = `palette.key_fresh` 8.12 → 10.97 ms(**+35 % · REGRESS**) · `key_extend` 5.31 → 6.55(**+23 % · REGRESS**) · `start.login.cpu3s` 440 → 470 · `start.conn.cpu3s` 410 → 470(+7~15 %) · `query.100k.frame_max` 66.28 → 70.28(+6 %) · `mem.rows100k.settled` 55.2 → 58.6.
- **변형 2 = 본체만 opt-level 2**(12-20 아침 · `opt-1220-var-o2` · 눈금 ×1.00 · 나머지 프로필 그대로) = `size.gui_bytes` 24,187,424 → 23,696,224(−491,200 · −2.0 %) · `size.cli_bytes` 10,503,760 → 10,323,560(−1.7 %) — 같은 코드의 O3(`opt-1220-final3`) 대비 `query.100k.total` 91.1 → 116.3 ms(+28 %) · `frame_max` 37.17 → 47.91(+29 %) · `palette.key_fresh` 7.56 → 8.25(+9 %) → **미적용**.
- **결론(12-20)** = 실행 파일은 속도를 내주지 않고는 더 줄일 프로필 손잡이가 없다 — 남는 크기 후보는 결정 번복이 필요한 S3~S6(TLS · 내보내기 형식 · 아이콘 묶음 · 아키텍처별 dmg).
- **판단** = 미적용(Cargo.toml 되돌림) — §4-2-c(D-578) "전역 s는 CPU +8~12 %라 버림"과 같은 성격. 팔레트 · 기동 CPU를 되찾으려면 뜨거운 목록을 더 넓혀야 하고, 그만큼 크기 이득이 준다. 채택 = 사용자 선택(크기 −11 % 대 반응 +23~35 %).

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
| ★ **증분 12-06(perf.sh full `--only build` 세 번 · 9e8e6760 · 헤드리스 · 셋째는 35분 쉬게 한 뒤 · 눈금 ×1.01 · `target/perf/20261206-151301` · `-152606` · `-161005`)** | 기준선(0410143d · 12-04) 대비 `build.incr.i18n_s` 10.6 / 11.7 / 11.4(기준 8.8 · +20~33 %) · `build.incr.core_s` 16.2 / 17.0 / 18.9(13.1 · +24~44 %) · `build.edit.i18n_s` 12.7 / 11.2 / 13.6(9.3 · +20~46 %) · `build.incr.nexa_ctl_s` 12.6 / 13.2 / 13.3(11.0 · +15~21 %) · `build.incr.settings_s` 8.6 / 9.2 / 9.5(8.2) / 변화 없음 = `bin_leaf` 7.3~7.9(6.8) · `edit.i18n_add` 32.3~32.9(32.0) · `edit.i18n_area_add` 11.9~13.7(12.2) · `test_norun` 8.0(BETTER) [실측] | **쉬게 한 뒤에도 같음 → 흔들림이 아니라 실제 증가로 판단**(문구 · 코어 · nexa-ctl을 건드린 뒤의 증분 +20~45 %) · 원인 미확정 — 기준선 뒤 crates 전체 +12.5천 줄(본체 +4.2천 ≈2 %)이라 줄 수로는 설명 안 됨 · 참고 분해(코어 touch 뒤 `--timings` · wall 26 s) = nexa-sql bin 9.8 · 드라이버 일곱 4.3~5.3(병렬) · nsql-run 4.6 · nsql-core 3.8 · nsql-io 3.1 · nsql-script 2.9 · nsql-catalog 2.9 s(기준선 시점 분해가 없어 어느 크레이트가 늘었는지 못 가름) · 조사 = T-561 · 기준선 갱신 안 함(사용자 확인 대기) |
| ★ **증분 12-07 원인 확정(T-561 ✅ · b94fc311 · [journal 12-07 §5](journal/2026-12-07.md))** | 12-06 +20~45 % = **코드가 아니라 측정 폴더 `target/perf-build/debug/deps`에 쌓인 증분 오브젝트(`*.rcgu.o` 317,475개 · 8.2 G)** — 기준선 커밋 0410143d 재측(새 폴더) = 기준선보다 전부 빠름(core 9.1 · i18n 7.1) · 현재 커밋 새 폴더 = core touch 11.6 · 9.9 s(기준선 수준) · 증분 캐시만 교체 = 효과 없음 · 묵은 `.rcgu.o`만 옮김 = 13.6 → 10.7 s · `--timings` = 크레이트 하나하나가 약 2배(rustc가 크레이트마다 deps 폴더를 훑는 비용) → 조치 = perf.sh 빌드 단계 전 `*.rcgu.o` 삭제 + `scripts/target-prune.sh` · 보완 뒤(`target/perf/20261207-032359`) = REGRESS 0 · BETTER 1 · PASS 10(incr.core 10.0 · i18n 7.9 · settings 7.4 · nexa_ctl 11.6 · bin_leaf 6.5 · i18n_add 28.9 · i18n_area_add 9.0 · clippy_tests 11.0) · 기준선 갱신 안 함(사용자 확인) |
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
6. **대책 ① 영역별 열거형 = 효과 있음(12-04 [실측] · 축소 실험 · Debug 증분 · `target/perf-build` · 측정용 브랜치 · main 반영 없음)**: 큰 `Msg`에 변이 하나 추가(끝) = `cargo build` 32.9 · 32.4 s · `cargo check` 13.9 · 13.8 s / **작은 영역 열거형 `AreaMsg`(nsql-i18n 안 · 본체 한 곳에서 사용)에 변이 하나 추가 = build 12.0 · 10.4 · 10.3 · 9.5 s · check 6.7 s** / 주석 한 줄(같은 밤) 9.3 s. → 새 문구를 작은 영역 열거형에 두면 추가 비용이 주석 수준(≈10 s)으로 내려간다. 기존 `Msg`를 쪼갤 필요 없이 **새 문구부터** 영역 열거형으로 가는 점진 도입이 가능 — 필요한 설계 = `t()`가 두 종류를 받게 하는 API · 설정 레지스트리 · 전수 시험(`ALL`)과의 정합. 큰 열거형 추가 32 s = 앞단(check) ≈14 s + 코드 생성 · 링크 ≈19 s → **대책 ②(본체 lib 분할)는 직접 재지 않음** · 이 구성으로는 이득 불확실 + 변경 범위 큼 → ①이 먼저. 한계 = 실험의 영역 열거형은 한 함수에서만 쓰였다(실제 영역은 여러 파일 → 조금 더 걸릴 수 있음). **채택 = 사용자 결정 대기.** → **시제품 [실측 12-04 02:3x · macOS Intel · Debug 증분 · `target/perf-build` · 측정용 브랜치 `exp-area`(삭제) · main 반영 없음]** = `Msg::Area(u8,u16)` + `area_msgs!` 매크로 + 테이블 편집기 문구를 쓰는 실제 세 파일: 영역에 문구 추가 build 10.4 · 10.3 · 10.3 s · check 7.1 s · 글만 수정 10.1 s · 도입 직후 전체 재빌드 79.2 s(한 번) — 쓰는 파일이 셋으로 늘어도 값 유지(위 한계 일부 해소 · 수십 파일이 쓰는 영역은 미측정). **설계안 = [130](130-i18n-area-enum-design.md) → ✅ 채택(사용자 12-04 · D-582 = 1~3단계) · 1단계 구현 ✓ 2dff7e5e(실제 영역 0 · 지표 `build.edit.i18n_area_add_s`는 첫 영역 뒤).** → **12-05 정규 흐름 실측(perf.sh `--level full --only build --no-build` 두 번 · 50d0d5c3)** = `build.edit.i18n_area_add_s` 11.4 s(11.8 · 11.4 · 10.5) · 12.2 s(12.2 · 11.8 · 12.4) 대 `build.edit.i18n_add_s` 32.1 s(기준선 32.0 · 둘째 실행만 · 첫 실행은 탐침 실패) → **영역 추가 ≈ 큰 `Msg` 추가의 36~38 %** · 12-04 시제품 10.3 s보다 +1~2 s(영역을 쓰는 곳 = nsql-settings 레지스트리 → 그 크레이트와 의존자가 다시 돈다 = 추정).

### 5-3. 하지 않을 것(근거 있음)

링커 교체(lld · mold — 링크 2 %) · 크레이트 잘게 쪼개기(T-515) · 공용 dylib(DR-27) · nightly 전용(Cranelift · 병렬 프런트엔드 — 재현성).

## 6. 로드맵(조각 · 지표 · 순서)

| 순서 | T | 조각 | 지표 키 → 목표 | 크기 | 선행 · 결정 |
|---|---|---|---|---|---|
| R0 | T-545 | `scripts/perf.sh` + 기준선(mac) + 이 문서 · 허용 편차 조정(기준선 3회 뒤) · Linux · Windows 부품 연결 · CI size 대조 · ✓ 12-20 `--only` 갱신이 `env.*` 줄을 덮어쓰지 않게(3ebc1bf2) · ✓ 12-26 Windows 부품 + 첫 기준선(§3-7) | 흐름이 3-OS에서 돈다 | 중 | 진행 중(✓ 12-20 시간 재측 = 후퇴 없음 · 남음 = Linux · Windows full · CI size · 조회 전 덤프 시각 · 기준선 갱신 = 사용자) |
| R1 ✅ | T-546 | 기동 `resumed` 구간 계측 + 빈 창 바닥 측정 — **끝(f6545bd7 · §1-1-a)** = 바닥 293 ms(실제 창) · 207 ms(헤드리스) | `start.floor.*` · `start.login.over_floor_ms` ≤ 150(D-580 · 실제 창 +112~130 = OK) · 남음 = Windows · Linux 바닥 | 소 | ✓ D-580 |
| R2 ✅ | T-547 | **적용됨(5b29d1a2 · D-579 ①)** · `wat` 끄기(S1) | 실제 GUI 24,364,936 → 23,891,760 B(−473,176 · −1.9 %) · CLI 불변(변형 실측 −605 KB보다 작은 까닭 = 새 프로필에서 `wast`가 이미 s) · 변형 값 `size.gui_bytes` −605 KB [실측 변형] · .wat 로드 불가 확인 | 소 | D-336a |
| R3 ✅ | T-548 | **적용됨(c6caf36e · D-578 · §4-2-c)** — GUI −13.8 % · CLI −22.7 % · 시간 REGRESS 0 · **끝(12-06)** = 71 A~G ✓(12-04) · Windows · Linux 크기 ✓(v0.12.0 3-OS 설치본 −10.6~−14.5 %) · 남은 선택지 = 드라이버 디코드 · 중간안 mid-s(새 조각이 필요하면 새 T-번호) | `size.gui_bytes` −3.95 MB · `size.cli_bytes` −3.10 MB [실측 변형 · strip 뒤] · full 속도 REGRESS 0 · 71 A~G | 소 | D-332 · 사용자 |
| R4 ✅ | T-549 | 창 표면 풀 상한 · 가려진 창 회수 — **12-20 목표 달성** = staging 중간 버퍼 회수(nexa-ui 57e9e44)로 `mem.login.idle_foot_mb` 51.4 → **43.4**(§2) · **끝(939bf00d · 12-09)** = 유휴 해제를 모든 창에(종전 = 메인 창만) · 실측 `target/perf/20261209-230213`(macOS · Release lite · 헤드리스 · 눈금 ×1.02) `mem.login.idle_foot_mb` 65.9 → **51.0**(−22.6 % · BETTER · 목표 45 미달 = 남는 것은 메인 창 앞 장 19 MB + 접속 창 앞 장) · `mem.rows100k.peak_mb` 91.4(목표 95 이하 = 창 고정 기준선 93.3에서 이미 충족) · `mem.conn.idle_foot_mb` 35.7 · 기동 시간 불변 · REGRESS 0 · **하지 않음** = 풀 상한 4 → 2(213차 실측 = 16 ms 재그리기에서 장이 모자라 프레임을 건너뜀 → 유지) · 기준선 갱신 = 사용자 확인 대기(미갱신) | `mem.rows100k.peak_mb` 133 → 95 · `mem.login.idle_foot_mb` 66 → 45 | 중 | R1 |
| R5 | T-550 | ⏸ 순수 로직 lib 분리 — **본문 편집 기준 보류 · 근거 없음**(시험 빌드 8.5 s · clippy 11.0 s · T-515 전례) · 문구 추가 31.3 s(3.4배) 대책 ① `Msg` 영역별 열거형 = **축소 실험에서 효과 있음**(추가 32 s → ≈10 s · §5-2 판단 6) → **[130](130-i18n-area-enum-design.md) 채택(D-582 · 1~3단계) · ✅ 1~3단계 끝(2dff7e5e · 50d0d5c3 · 영역 파일 14개) · perf 지표 `build.edit.i18n_area_add_s` 12.2 s 기준선 등록됨(19a78a68 · d545bdd7)** · ② 본체 기능 lib 분할은 직접 재지 않음 | 다시 꺼낼 조건 = `build.test_norun_s` · `build.clippy_tests_s` REGRESS · `build.edit.i18n_add_s` 대책 채택(사용자) | — | 사용자 결정 |
| R6 | T-551 | TLS 공급자(S3) — 변형 실측 끝(§4-2-d · lite TLS = nsql-net뿐) · **⏸ 보류(D-581 ③ · aws-lc-rs 유지)** | `size.gui_bytes` −688 KB · `size.cli_bytes` −692 KB [실측 변형] · (12-03 추정 −1.2 MB) | 중 | D-348 · D-331(사용자) |
| R7 | T-552 | 부분 다시 그리기(T-198) | 2 MB 타이핑 편집기 몫 9 → 3 ms | 대 | R1 · R4 · T-198 보류 해제(사용자) |
| R8 | T-553 | 내보내기 형식 확장 분리(S4) | `size.cli_bytes` −2.1 MB | 대 | DR-3 원장(사용자) |
| R9 | T-554 | 결과 데이터 열 지향(T-102) | `mem.rows100k.settled.resultdata_mb` 21.3 → 11 | 대 | 측정 조각 · D-486 보류 해제(사용자) |
| R10 | T-555 | 긴 줄 폭 캐시 띠 단위 | 32 MB 한 줄 열기 7.1 s → 1 s | 중 | 🚧 1단계 12-10(보이는 구간만 그리기 · 같은 글자 폭 한 번만 · 이중 측정 제거 · Debug 32 MB 열기 7.38 → 1.60 s · 다시 그리기 552 → 47 ms · HWM 605 → 348 MB · `scripts/perf-longline.sh` · journal 12-10 §8) · **2단계 12-11** = 띠 표(2ccd966 · +194 → +66 MB) · 값 창 사본 제거(e95b692d · +66 → +34 MB · HWM 221 → 187 MB · 다시 그리기 37 ms · journal 12-11 §6) · 남음 = 고정폭 공식 · IME 조합 중 줄 전체 측정 · Release 재측정 |
| R13 | T-561 | ✅ 12-07 해소 = 원인 = 측정 폴더에 쌓인 `*.rcgu.o`(코드 아님) · 조치 b94fc311(perf.sh 빌드 전 삭제 + `target-prune.sh`) · 보완 뒤 REGRESS 0 · 남음 = 평소 빌드 폴더 정리 · 기준선 갱신 = 사용자 결정(§5-1 ★ 12-07) ‖ 원래: 빌드 증분 후퇴 조사(12-06 · §5-1 ★) — 기준선 커밋 0410143d를 같은 기계에서 다시 재서 대조 → 늘어난 크레이트 · 원인 가르기 · **착수 = 사용자 확인 대기** | `build.incr.core_s` 16.2~18.9 · `build.incr.i18n_s` 10.6~11.7 · `build.edit.i18n_s` 11.2~13.6 s → 기준선(13.1 · 8.8 · 9.3) ±15 % 안 또는 원인 설명 | 소~중 | 사용자 확인 |
| R12 ✓ | T-559 · T-560 | Go to Anything 남은 속도 — **a c277cac1 · b a597ebbd · c · d 8d79d7e2 · palette 단계 50d0d5c3 ✓** · 남음 = 사용자 보류분만(@ · # 첫 아웃라인 계산 · 한글 자모마다 거르기 = D-584 ⑦ · (e) `redraw_rect` = 하지 않음 D-584 ③) | 글자당 ≤ 10 ms → 기준선 `key_fresh` 8.00 · `key_extend` 5.29 ms = **충족** | 중 | D-584 |
| R14 ✓ | — | **12-20 밤 크기 · 메모리 묶음** = 아이콘 692장 무손실 재압축(97ef250e · `size.gui_bytes` −290,816 B · −1.2 %) · 설치본 압축(0ff81006 · §4-4) · staging · 닫힌 탭 캐시 · `row_order` 회수(57e9e44 · 2b4dde65) · 진행 표시 33 ms(57e9e44) | `size.gui_bytes` 24,187,424 · `mem.login.idle_foot_mb` 43.4(최종 대조 43.6) | 소 | 기준선 갱신 = 사용자 확인 · 남은 후보 = T-578 · 새벽 추가 = 헤드리스 한 번 그리기 b51216bb → 아침 ecf5713b(먼저 온 쪽이 한 번 · 첫 그리기 시점 유지) · B6 5f8b5565(효과 흔들림 안) · 본체 s · O2 변형 미적용(§4-2-f) · A5 메뉴 배율 강제 5e864983 · deb −23.9 % · rpm −38.0 % 실제 포장(§4-4) · **B7 글꼴 캐시 회수**(12-27 · nexa-ui bfe0a3b · 2f0a884b · [측정] Windows · **Debug** · 헤드리스 · 1400×900 · 한글+영문 SQL 120줄 · `mem.dump`의 `font.*` 줄 = 기준선 지표 아님): 글꼴 크기 다섯 번 바꾼 뒤 `mem.trim` = `font.glyph_bytes` 179,631 → 57,681 B · `font.adv_len` 512 → 249 · footprint −238 KB / 글꼴 그대로 = 변화 없음(57,675 → 57,681 · 249) · 전진 폭 상한 16,384항목/글꼴 · Release 수치 · 주기 정리 길 · 정리 직후 첫 그리기 시간은 재지 않음([journal 12-27 §3](journal/2026-12-27.md)) · **C4 탭 툴팁 대기 깨움**(12-27 · 00b0716d · [측정] Windows · **Debug** · 헤드리스 · 1400×900 · `scripts/perf-wakes.sh` = 기동 명령 `perf.counts`의 구간 차 · 기준선 지표 아님): 포인터를 편집기 탭 위에 둔 3초의 깨움 190~192 → **9~11**(유휴 3초 = 7 · 그리기 5~8 → 2) · 툴팁 동작 = 시나리오 `tab-tooltip` 9/0 · 접속 창 툴팁 · 실제 창 수치 · Release는 재지 않음([journal 12-27 §6](journal/2026-12-27.md)) · **T-578 C5 AI 스트림 그리기 상한**(f25eb126 · Windows Debug · 헤드리스 · 2026-12-27) = 모의 200조각 그리기 95~108 → **57~68** · 깨움 99~112 → 61~73(50조각 30~32 → 26~35 = 차이 없음 · 4조각 그대로) · 마지막 조각 반영 확인 · 실제 스트림 · 실제 창 · Release는 재지 않음 · ★ 헤드리스의 애니메이션 구간 그리기 수는 프레임 상한이 아니라 그리기 속도에 묶인다(event_loop `ControlFlow::Poll` · 실제 창 값의 2~3배로 나옴 — 구간끼리 견줄 때 주의)([journal 12-27 §8](journal/2026-12-27.md)) · ★ 모의 AI 조각 간격은 시계로 고정(e1284d50 · 종전 `sleep(5ms)`는 Windows 타이머 해상도에 따라 15.6 ms로 늘어져 200조각 그리기 수가 65~79 / 97~120 두 무리로 갈렸다 · 고친 뒤 65~75 한 무리 · §8의 C5 전후 값은 그 영향을 받은 값 · [journal 12-27 §22](journal/2026-12-27.md)) |
| R11 | T-556 | 아이콘 묶음(S5) · mac 아키텍처별 dmg(S6) | 크기 · 내려받기 | 중 | D-330 · 배포 형식(사용자) |

**12-06 측정 기록(개발 · 헤드리스 · macOS · Release lite · [journal 12-06 §18](journal/2026-12-06.md))**: `--only size`(`target/perf/20261206-150533` · 00e903e8 상당) = GUI 24,240,544 B(+1.5 % · PASS) · CLI 10,450,424 B(+1.0 %) / full `--only scenario,memory,build`(`-151301` · 9e8e6760) = 큰 파일 `mem.open6m` 42.8 · `open20m` 59.9 · `open65m` 112.3 MB(전부 PASS) · `open.stall_count` 0 · `mem.leak.open6m_mb_per_cycle` 0.000 · `mem.rows100k.settled` 56.2 MB(+2.4 % PASS) · MISSING 4 = startup 단계를 `--only`로 뺀 탓(실제 누락 아님) / 빌드 = §5-1 ★ · T-561 · 기준선 갱신 안 함.

**남은 측정(§3 흐름에 넣을 것)**: ~~`Msg` 하나 추가 증분~~(✓ 12-03 `build.edit.i18n_add_s` 31.3 s · 기준선 편입 = 사용자 확인) · ~~문구 추가 대책 시범 값~~(✓ 12-04 ① 실측 · ② 미측정 · §5-2 판단 6) · 큰 파일 "다 열릴 때까지" 시간(`open.*.fill_ms` = UI 스레드 몫 0.0 ms뿐 · 적재는 스레드) · CLI render 단계 · `resumed` 내부 · 입력 가능 시점 · 드라이버 확장 dlopen · Oracle 외 접속 · 종료 · Apple Silicon / Universal · Linux · Windows 같은 HEAD · ~~프로필 중간안~~(✓ 12-03 mid-s §4-2-b) · mid-s 정식 프로필 적용 뒤 full + 71 A~G(스크롤 · 래스터 부하) + strip 확인 · 뜨거운 목록 줄이기 · 늘리기 · mid-s 10만 행 메모리 안정 +5 % 재판정 · Windows · Linux 크기.

**사용자 결정(12-03 밤 · [D-578 · D-579](10-decision-record.md) · journal 12-03 §9 · §10)**: S2 = ✅ 적용(D-578) · 기준선 = 다시 뜬다(크기 8개 갱신 · 시간 · 메모리 실행 대기) · **S1 `wat` = 끈다**(T-547 · 지연 로딩 가능성 조사 T-557) · **문구 추가 대책 = 작은 실험으로 먼저 잰다**(T-550 · main 반영 없음) · **thin 로컬 프로필 = 두지 않는다** · **mac 기동 예산 = 바닥(T-546)을 잰 뒤 정한다**(그때까지 300 ms 유지 + "초과 · 원인 조사 중") · **S3 TLS = 변형 빌드로 먼저 잰다**(T-551) · **S4 내보내기 분리 = 보류 유지**(D-432) · **S5 아이콘 = 보류 유지**(D-330) · **S6 아키텍처별 dmg = 하지 않음(Universal 유지)** · **T-198 · T-102 = 보류 유지**(D-437 · D-486 · T-198은 T-549 창 표면 수 먼저).

**실험 세 건의 사용자 결정(12-04 새벽 · D-581)**: T-550 = **설계안을 먼저 본다**(구현 없음 · 영역 하나를 실제로 옮겨 본 측정 포함 · §5-2 판단 6) · T-551 = **보류**(aws-lc-rs 유지 · 절감 ≈0.7 MB < 위험 · 검증 비용 · D-348 유지 · §4-2-d) · T-557 = **지금은 넣지 않는다**(가능함과 방법만 문서에 · 쓰려는 사람이 생기면 그때 · §4-2-e). ~~T-550 설계안 채택 여부~~(✓ 12-04 D-582 = 1~3단계 채택 · 4단계는 하지 않음). **남은 사용자 결정**: ~~mac 기동 예산 값~~(✓ 12-04 D-580 = 바닥 + 150 ms) · 기준선 갱신(매번).
