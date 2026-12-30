# 131 — 확장 장식 API(T-166 ②) 설계

> 📐 **설계(12-06 · 개발 세션 작성 · 협업이 번호 배정) · ✅ 1차 구현(12-06 · nexa-sql 5284c0da · nexa-ui 52c5d57 · §8 a~h 선택 그대로) · 초안과 달라진 점 = §9(앞 절보다 우선) · §8 = ✅ 사용자 확정 12-06 D-585 ①~⑧(선택 그대로) · 성능 측정 = 다음 릴리스 게이트 때(D-585 ⑨)** · 이력 = [journal 12-06 §2](journal/2026-12-06.md)
> 개발 세션 초안(12-06) · 사용자 결정 D-584 ⑧ "설계 + 1차 구현" · 바탕 = 68 E2 · 50:217 · 51 §8-6 · 75 · 협업 조사(12-05 밤 · Q1~Q7 · [journal 12-06 §1](journal/2026-12-06.md)).
> 이 초안의 선택은 **개발이 보수적으로 정한 것**이다 — §8에 모았고 **12-06 사용자가 전부 그대로 확정**(D-585 ①~⑧).

## 1. 무엇을 · 왜

확장(WASM 플러그인)이 편집기 본문의 **글자 범위에 표시**(배경 채움 · 밑줄 · 물결 밑줄 · 외곽선)를 얹을 수 있게 한다.
지금 확장은 명령 실행과 글 바꾸기만 할 수 있고 화면에 표시를 더하는 길이 없다(조사 Q2 "일반 장치 없음").
쓰임 = TODO/FIXME 표시 · 린트 결과 물결 · 같은 식별자 강조 · 사용자 정의 낱말 강조.

하지 않는 것(1차): 글자색 바꾸기 · 굵게 · 여백(거터) 아이콘 · 줄 배경 · 미니맵 띠 · 팬텀/인라인 글 · 마우스 올림 글(hover) ·
Rainbow 괄호를 이 장치로 옮기기(68 E2의 뒤 절반 = `BracketOpts.rainbow` 제거는 별도 조각).

## 2. 원칙(기존 불변식과의 관계)

| 원칙 | 이 설계에서 |
|---|---|
| 페인트 경로에서 확장을 부르지 않는다(50:217 · 39:260) | 확장은 **범위를 계산해 넘기기만** 하고 그리기는 코어(nexa-ctl) · 매 프레임 콜백 없음 |
| 좌표 = 글자 인덱스(61 §1) | 범위 = `[from, to)` 글자 인덱스 · 줄을 넘는 범위 허용 |
| 본문 변경은 nexa-ctl의 한 곳(`TextBuf::splice`) | 그 자리의 변경 기록에 글자 좌표를 더해, 장식이 **편집을 따라 움직인다**(확장을 다시 부르지 않고) |
| 쓰기 성격의 요청은 큐 → 호출 뒤 호스트가 적용(D-198) | 장식 요청도 큐 · 호출이 끝난 뒤 검증하고 적용 |
| 부하원은 원장 + 끄는 키(39 §3) | 설정 `extensions.decorations`(끄기) · `extensions.decoration_max`(상한) · 원장 새 행 |
| 지연 로딩 | 장식이 하나도 없으면 페인트 · 편집 경로의 추가 비용 0(빈 목록 검사 한 번) |

## 3. 코어 장치(nexa-ui · nexa-ctl)

### 3-1. 변경 기록에 글자 좌표

`LineChange { first, removed, inserted }`에 `at`(글자 위치) · `del`(지운 글자 수) · `ins`(넣은 글자 수)를 더한다.
`TextBuf::splice`가 이미 한 건씩 적으므로 추가 계산 없음(지역 변수 재사용). 통째 교체(`set_string` · `adopt` · `replace_many`)는
종전대로 세대(epoch)를 올린다 = 소비자는 전부 버린다.

### 3-2. `TextBox` 장식 층

```rust
pub enum DecoKind { Fill, Underline, Squiggly, Outline }
pub struct DecoStyle { pub kind: DecoKind, pub color: Color }
impl TextBox {
    /// 층 `key`의 장식을 통째로 바꾼다(빈 목록 = 층 삭제). 바뀌었으면 true.
    pub fn set_decorations(&mut self, key: &str, style: DecoStyle, spans: Vec<(usize, usize)>) -> bool;
    pub fn clear_decorations(&mut self, key_prefix: &str) -> bool;   // 접두가 같은 층 전부
    pub fn decorations(&self) -> impl Iterator<Item = (&str, DecoStyle, &[(usize, usize)])>;  // 덤프 · 시험
}
```

- 층 = (key, style, 정렬된 비겹침 범위 목록). 한 층 = 한 스타일(범위마다 스타일을 달리 하려면 층을 나눈다 — Sublime `add_regions(key, …)`와 같은 꼴).
- **편집 추적**: 층 묶음이 `(epoch, change_seq)`를 기억한다. 페인트 · 조회 전에 `sync` = 그 뒤의 변경을 차례로 적용:
  - 범위 앞의 변경 = 길이 차만큼 민다 · 범위 뒤의 변경 = 그대로
  - 범위 **안에 걸친** 변경 = 그 범위를 **버린다**(틀린 자리에 남는 것보다 사라지는 쪽 · 확장이 다음 계산에서 다시 준다)
  - 범위의 시작 · 끝 경계에 딱 붙은 순수 삽입 = 범위 밖으로 본다(범위가 늘어나지 않는다)
  - epoch가 다르거나 기록이 넘쳐 버려졌으면(512건) = 전 층 삭제
- **그리기**: 줄마다 그 줄과 겹치는 범위를 이분 탐색으로 찾아 그린다(찾기 강조와 같은 자리 · 선택 아래). Fill = 반투명 둥근 채움(α 0.28) ·
  Underline = 글자 아래 1px · Squiggly = 기존 링크 물결 그리기 재사용 · Outline = 1px 둥근 테두리. 소프트 줄바꿈 행도 같은 식.
- 상한: 층 수 32 · 한 층의 범위 20,000(넘는 요청은 앞에서부터만 받는다 · 호스트가 로그).

## 4. 호스트 API(nexa-sql · WASM)

### 4-1. 능력

메타 `capabilities`에 **`editor.decorate`**(68:50의 이름). 선언하지 않고 import만 있으면 로드 거부(기존 `editor.write` 규칙과 같음).
위험 능력 아님 = 첫 사용 재확인(D-372) 대상에서 뺀다(본문 · 파일 · 설정을 바꾸지 않는다) · 설치 동의 창의 능력 칸에는 한 줄로 보인다.

### 4-2. import 하나

```
nx_editor_decorate(ptr) -> i32      // ptr = 길이 접두 JSON · 반환 1 = 큐에 넣음 · 0 = 거절
{"key":"todo","style":"fill|underline|squiggly|outline","color":"warn","regions":[[10,14],[30,35]]}
```

- `key` = 확장 안의 층 이름(영숫자 · `_` · `-` · `.` · 32자) → 호스트가 `<확장 id>:<key>`로 붙인다(다른 확장의 층을 건드릴 수 없다).
- `regions` 빈 배열 = 그 층 삭제. 좌표 = 호출 때 받은 본문 스냅샷 기준.
- `color` = 이름 또는 `#rrggbb` · `#rrggbbaa`. 이름표(테마가 답한다 · 밝은/어두운 테마에서 함께 바뀐다):
  `accent` · `warn` · `danger` · `ok` · `muted` · `comment` · `string` · `keyword` · `number` · `function` · `type`.
  모르는 이름 = `accent`. Sublime scope 문자열(`region.redish` · `invalid.illegal`)의 셀렉터 매칭은 **하지 않는다**(이 프로그램에
  scope → 색 장치가 없다 = 조사 Q3 · 필요해지면 이름표에 별칭을 더한다).
- 적용 시점 = 호출이 끝난 뒤(큐) · 본문 판(`rev`)이 호출 시작 때와 다르면 **버린다**(낡은 좌표).
- 호출당 요청 16개 · 요청 하나의 JSON 256 KB.

### 4-3. 언제 부를 수 있나

| 호출 | 장식 요청 | 본문 읽기 |
|---|---|---|
| 명령(`nx_ext_run`) | 받는다 | 종전대로(`editor.read` 선언 때) |
| 사건 `edit` · `doc`(open · activate) | **받는다**(관찰 전용의 예외 — 본문을 바꾸지 않는 요청이라서) | `editor.read` + `editor.decorate`를 함께 선언한 확장에만 스냅샷을 준다(1 MB 글자 넘는 문서 = 주지 않음) |
| 사건 `caret` | 받는다 | 주지 않는다(캐럿 이동마다 본문 복사를 피한다 · 구간만) |
| 포맷 · 프롬프트 변환 | 받지 않는다 | — |

사건 처리기의 그 밖의 요청(편집 · 파일 · 설정)은 종전대로 버린다.

### 4-4. 수명

- 탭을 닫으면 그 탭의 층이 함께 사라진다(편집기 인스턴스에 산다).
- 확장을 끄거나 지우거나 다시 읽으면(dev 핫 리로드 포함) 그 확장의 층을 전 탭에서 지운다.
- 설정 `extensions.decorations`를 끄면 전 확장의 층을 지우고 요청을 받지 않는다.
- 저장하지 않는다(세션 복원 뒤에는 확장이 사건에서 다시 준다).

## 5. 설정 · 원장

| 키 | 꼴 · 기본 | 뜻 |
|---|---|---|
| `extensions.decorations` | Bool · on | 확장 장식 전체 끄기(끄면 그리지 않고 요청도 버린다) |
| `extensions.decoration_max` | Int · 5000 | 확장 하나가 한 문서에 둘 수 있는 범위 수(전 층 합 · 넘으면 앞에서부터만) |
| `extensions.view_chars` | Int · 30000 | 본문이 이 글자 수 이상이면 확장에 보이는 범위만 준다(T-587 · 12-31 · 0 = 끔 = 늘 전체) — 큰 문서에서 장식 확장이 연료를 다 쓰고 건너뛰지 않게 · 장식은 보이는 범위(위아래 50줄 여유)에만 생기고 스크롤을 따라온다(사건 `view`) · `view` 를 구독한 확장에는 그 범위의 글만 뜨므로 100만 글자 초과 문서도 된다(765e2f6a) |

39 §3 새 행 = "확장 장식" — 메모리(범위 16바이트 × 수) · 편집마다 sync O(층의 범위 수) · 페인트는 보이는 줄만 · 끄는 키 위 둘.

## 6. SDK · 예제

- SDK(`extensions/sdk/nexa-ext-sdk`): `host::decorate(key, Style::Fill, "warn", &regions)` · `Capabilities::EDITOR_DECORATE`.
- 예제 확장 `highlight-todo`(새 패키지): `edit` · `doc` 사건과 명령 "Highlight TODO: refresh"에서 본문의 `TODO` · `FIXME` · `XXX` 낱말을 찾아
  `fill`/`warn`으로 표시 · 명령 "Highlight TODO: clear". 설정 `ext.highlight_todo.words`.

## 7. 검증

- nexa-ctl 단위: 편집 추적(앞 삽입 · 뒤 삽입 · 범위 안 편집 = 삭제 · 경계 삽입 · 여러 줄 삭제 · 통째 교체 · 기록 넘침) · 무작위 편집을 단순 모델과 대조.
- nexa-sql 단위: JSON 검증(key · style · 색 · 좌표 역전 · 상한) · 능력 없는 호출 거절 · 사건 처리기의 장식만 통과 · 낡은 판 버림.
- V1 `ext-decorations`(헤드리스): 예제 확장을 dev 폴더로 읽고 파일을 열어 `editor.deco.dump:<파일>`(새 기동 명령)로 층 · 범위 판정 →
  앞줄에 글을 넣은 뒤 범위가 밀렸는지 → 확장 끄기 = 층 0.
- 성능(지표를 먼저 적는다 · D-577): `scroll.*` · `type.*` 기존 지표가 장식 0개에서 변하지 않을 것(±허용 폭) · 장식 5,000개에서 글자 입력 한 번의
  sync 시간 = 새 지표 `deco.sync_5k_us`(목표 ≤ 200 µs · 헤드리스).

## 8. 개발이 정한 것(✅ 사용자 확정 12-06 · D-585 ①~⑧ = 아래 선택 그대로 · "다른 길"은 버림)

| # | 선택 | 다른 길 |
|---|---|---|
| a | 1차 스타일 = 채움 · 밑줄 · 물결 · 외곽선(글자색 · 굵게 · 거터 아이콘 없음) | 68:51 원안은 `fg · underline · bold` |
| b | 범위 안을 고치면 그 장식은 사라진다(다음 계산까지) | 범위를 늘이거나 줄여 유지 |
| c | 색 = 고정 이름표 + hex(Sublime scope 매칭 없음) | scope → 색 매핑 장치를 새로 |
| d | `editor.decorate`는 첫 사용 재확인 없음(설치 동의 칸에만) | `editor.write`처럼 재확인 |
| e | 사건 처리기에서 장식 요청 허용 + `edit`/`doc` 사건에 본문 스냅샷 제공(1 MB 이하) | 명령에서만 허용 |
| f | Rainbow 괄호를 이 장치로 옮기는 일(68 E2 뒤 절반)은 하지 않음 | 함께 이관 |
| g | 설정 기본 = 켬(`extensions.enabled`가 기본 꺼짐이라 확장을 쓰는 사람에게만 영향) | 기본 끔 |
| h | ABI 판 = `abi:1` 유지 + 추가분(v1.4 · 기존 관례) | abi 2 |

## 9. 1차 구현(12-06 · nexa-sql 5284c0da · nexa-ui 52c5d57) — 초안과 달라진 점

| # | 초안 | 구현 |
|---|---|---|
| ① | §4-2 import 인자 | `nx_editor_decorate(ptr) -> i32` 하나 — `key`는 JSON 안 |
| ② | §3-2 API | `set_decorations` · `clear_decorations` · `decorations`(**사본 `Vec`**) + **`decoration_count`** 추가 |
| ③ | §4-3 사건 `doc`(open · activate) | **activate만** 장식 요청 · 본문 스냅샷 — open · close는 활성 문서가 아닐 수 있어 장식 요청을 버린다 |
| ④ | §4-2 본문 판(`rev`)이 다르면 버림 | **넣지 않음** — 적용이 호출 직후 같은 스레드라 판이 바뀔 틈이 없다 |
| ⑤ | §3-2 · §5 상한 넘침 = 층 단위 | **그 확장의 전 층 합**에서 남은 몫만큼 앞에서부터 받는다(로그 한 줄) |
| ⑥ | §4-2 색 | 고정 색(이름표)의 알파를 생략하면 **0x47** |

**구현 자리**
- nexa-ui(nexa-ctl): `edit/deco.rs`(층 모델 · 편집 추적 = 앞 변경 = 민다 · 범위 안 = 버린다 · 경계 삽입 = 밖 · 통째 교체 · 기록 넘침 = 전부 삭제) · `LineChange`에 `at` · `del` · `ins` · `TextBox::set_decorations` / `clear_decorations` / `decorations` / `decoration_count` · 페인트 전 sync · 채움 · 외곽선 = 찾기 강조 자리 · 밑줄 · 물결 = 링크 밑줄 그리기 재사용.
- nexa-sql: import `nx_editor_decorate`(ABI v1.4 = `abi:1` 유지) · 능력 `editor.decorate` · 요청 검증 `deco_from_json` · 사건 처리기의 장식 요청만 예외 통과 · `edit` / `doc` activate 사건에 본문 스냅샷(`editor.read` + `editor.decorate` 선언 · 1 MB 글자 이하 · caret 제외) · 적용 = `ext_apply_decos`(편집 요청보다 먼저) · 정리 = `ext_prune_decos`(확장 적용 때마다) + dev 리로드 때 · 설치 동의 창 편집기 칸에 "decorate".
- 설정 2(문구 영역 `set_ext`) = `extensions.decorations`(Bool · on) · `extensions.decoration_max`(Int 0~20000 · 5000) · 분류 = 확장 관리자.
- SDK = `Editor::decorate(key, Deco, color, regions)` · `clear_decorations` · `deco_json` · 예제 확장 `extensions/highlight-todo` 0.1.0(110 KB · `min_app` 0.11.2 · capabilities `editor.read` · `editor.decorate` · `events` / 사건 `edit` · `doc` · 명령 Refresh · Clear) + `index.json` 행(`nsql ext pack`) · `scripts/ext-build.sh` / `.ps1` 한 줄씩.
- 기동 명령 `editor.deco.dump:<파일>` = 머리 `layers=N spans=M` + 층마다 `열쇠|모양|색|a-b,…`.

**검증(개발)** = nexa-ui 717/0(deco 6 + TextBox 1 새 시험 · 무작위 편집 대조 포함) · nexa-sql 작업공간 1,686/0/9 · clippy 1.99.1 + 1.100.0 ✓(두 저장소) · V1 `ext-decorations` 15/0(a 층 둘 · b 삽입 뒤 밀림 · c 편집 사건 뒤 재계산 · d 지우기/다시 · e 상한 2 + 로그 · f 설정 끔 · g 확장 끔) · 헤드리스 캡처 1장으로 모양 확인(TODO 채움 · FIXME/XXX 물결 · TODOS 무표시 · 캡처 삭제) · `nsql ext check extensions` = 7 패키지 0 문제 · check-3os --quick ✓.

**미확인 · 남음** = ① 성능 지표(장식 0개에서 기존 지표 불변 · 새 지표 `deco.sync_5k_us`) = 다음 릴리스 게이트 때 잰다(D-585 ⑨ · perf.sh = Release lite · D-577) ② 소프트 줄바꿈 행 · 어두운 테마 · Windows/Linux 모양 = 실기 ③ `extensions/sdk`의 `cargo clippy --target <호스트>` 6건 실패 = 이번 변경 전부터(SDK buf의 raw pointer · CI 대상 아님 · 관찰) ④ 다른 예제 wasm은 SDK가 바뀌었지만 다시 빌드 · 배치하지 않음(동작 불변 · 바이트가 바뀌면 색인 지문도 바뀌므로 필요할 때만) ⑤ 68 E2 뒤 절반(Rainbow를 이 장치로) = 하지 않음으로 닫음(§8 f · D-585 ⑥).
