# 75 · 확장 SDK · 동적 로딩 — 조사 보고서 + 구현(사용자 09-23)

> 요청: "Extension에서 필요한 **SDK 구성 방법과 샘플 프로젝트** · 그 위에 **Rainbow Pairs를 개발한 소스와 컴파일되어 동적 로딩될 파일의 별도 생성·업로드** · 이를 **내려받아 적용하는 동적 로딩 기술**을 상세히 조사해 보고서로 · 미개발분은 개발까지".
> 결과: **전부 개발했다** — SDK 크레이트 `nexa-ext-sdk` · 샘플 2종 · WASM 런타임(`wasmi`) · 매니저 `kind = wasm` 설치 · 공식 패키지 `rainbow-pairs 1.1.0`(76 KB `.wasm`) · 빌드/배치 스크립트. ~~남은 것 = 핫 리로드~~ ✅ 11-05 핫 리로드(포커스 복귀 · `extensions.dev_reload` · journal 11-05 §4) · `nsql ext check/pack` · 인덱스 서명(D-373 구현 대기) · 장식 API(§9 · T-166 (11-01 정합)) · (이력 09-23 = 설정 스키마 동적 등록 · 동적 명령 라벨 · 개발 모드 핫 리로드 · 서명 · 능력 승인).
> 선행 문서 = [50 확장 시스템](50-extension-system.md)(§2 실행 방식 비교 · §4 3층 · §7 개발자 경로 · §12 SDK 최소 표면 · §13 테스트) · [68 확장 개발자 API](68-extension-developer-api.md) · [22 §0 DR-29](22-driver-extensions.md)(드라이버는 cdylib) · nexa-dir2 ADR-0005(wasmi 미리보기 플러그인 선례).

## 0. 결론 여섯 줄

1. **동적 로딩 기술 = WASM(`wasmi` 인터프리터)** — D-87 ①을 구현으로 확정. 한 `.wasm`이 3-OS·모든 CPU에서 같은 파일(OS별 빌드·서명·로더 차이 0) · 샌드박스 기본(연료·메모리·시간 상한 · 호스트 import 외 접근 불가) · 바이너리 +0.6 MB(실측 §8) · 정책 층은 계산이 거의 없어 인터프리터 속도로 충분.
2. **cdylib(C ABI · dlopen)는 UI 확장에 쓰지 않는다** — OS별 3벌 산출물 · 격리 0(패닉·메모리 오염이 앱을 죽임) · Rust ABI 불안정 → C ABI 코덱 필요. 드라이버(DR-29)처럼 "네이티브 라이브러리를 붙여야만 하는 것"에만 남긴다.
3. **SDK = 게스트 크레이트 하나 `nexa-ext-sdk`**(의존 0 · `extensions/sdk/`) — 앱의 `Extension` 트레이트 5메서드를 그대로 `trait Extension { meta · on_settings · disabled · run }`로 옮기고 `export_extension!(MyExt)` 한 줄이 wasm export 5개를 만든다. 버퍼 = 4바이트 LE 길이 + UTF-8 · 메타/설정/효과 = JSON(ABI v1).
4. **Rainbow Pairs = 첫 WASM 확장**(`extensions/sdk/samples/rainbow-pairs` → `extensions/rainbow-pairs/rainbow_pairs.wasm` · kind `wasm` · 1.1.0). 설치하면 **내장판을 대체**하고(같은 id) 로드에 실패하면 내장이 폴백. 쌍 표·색칠·이동·자동 닫기는 여전히 코어(nexa-ctl) — 확장은 색 층만(51 §13).
5. **업로드 = 저장소 폴더**(`extensions/<id>/` + `index.json` 한 줄 → `main`에 병합되면 raw URL로 즉시 배포 · 지금 방식) 또는 **GitHub Releases 자산**(`files[].url` 절대 URL · 이번에 추가). 둘 다 sha256 필수.
6. **내려받아 적용** = 매니저가 `extension.json` → 파일 GET(curl) → sha256 검증 → `<설정>/extensions/<id>/<ver>/` 보관 → `installed.json` 기록 → 호스트 `Registry::sync_wasm`이 모듈 로드(검증·컴파일 · 메타 export 1회 호출) → 설정 적용 · 명령/메뉴 등록. 삭제 = 내림 + 내장 복귀. 앱 재시작 불필요.

## 1. 현황 조사(구현 전)

| 층 | 있었던 것 | 없었던 것 |
|---|---|---|
| 호스트 API | `Extension` 트레이트 5메서드 · `EditorOps` 5 · `ExtensionEffect{bracket_opts}` · `Registry`(내장만) | 문자열 id/라벨(전부 `&'static str`·`Msg`) · WASM 인스턴스 |
| 매니저 | `index.json`/`extension.json` v1 · GET(curl)+sha256+보관+배치+`installed.json` · 켬/끔/삭제 · 패널·뷰 탭 · 다운로드 추적 | `kind = wasm`/`process` **설치 거부** |
| 런타임 | nexa-dir2 `preview/wasm.rs`(wasmi 1.1 · 연료·메모리·시간·브레이커) 선례 | nexa-sql 안에는 없음 |
| SDK | 50 §7 표(`nexa-plugin-sdk` · WIT · 템플릿)는 **설계만** | 크레이트 · 샘플 · 빌드 스크립트 |
| 결정 | DR-16(WASM) · D-87 ①(권장) · D-88~90(대기) | — |

## 2. 실행 방식 재확인(이번 요구 기준)

| 기준 | WASM(`wasmi`) ✅ | cdylib(C ABI) | 프로세스(JSON-RPC) |
|---|---|---|---|
| 산출물 | **1개**(3-OS · x64/arm64 공통) | OS × CPU **6개**(win/mac/linux × x64/arm64) | 스크립트/실행 파일 OS별 |
| 격리 | 연료·메모리·시간 상한 · import 외 접근 0 · 트랩 = 그 확장만 | 없음(패닉 = 앱 종료 · `catch_unwind` 한계) | 완전(프로세스) |
| 호출 비용 | 인스턴스 생성 ~0.1 ms + 인터프리트(정책 층은 µs) | 0 | 왕복 0.1~1 ms |
| ABI | 버퍼+JSON(안정 · 언어 무관 · Rust/C/Zig/AssemblyScript) | C vtable 코덱 설계·버전 관리 | JSON |
| 앱 크기 | +0.6 MB(wasmi) | 0 | 0 |
| 배포·서명 | 파일 1 + sha256 | OS별 코드 서명(macOS notarize) | OS별 |
| 결론 | **UI 확장 기본**(DR-16) | 드라이버(DR-29)만 | 격리 선택 모드(T-118 ④) |

## 3. ABI v1(호스트 ↔ 게스트 계약)

```
게스트 export                        호스트 import(env)
  memory                               nx_editor_op(op: i32, flag: i32) -> i32   op = 1 goto_bracket · 2 expand · 3 sibling_prev ·
  nx_alloc(len) -> ptr                                                             4 sibling_next · 5 parent · 6 child
  nx_ext_meta() -> ptr                 nx_log(ptr)                                 로그 한 줄(호출당 32줄 · 512자)
                                       nx_host_get(kind, ptr, cap) -> i32          ★ 호스트 상황(09-30 · docs/97): kind 1 = 활성 문서 경로 · 게스트 버퍼에 길이 접두+본문 · 반환 = 길이/-1
  nx_ext_settings(ptr) -> ptr
  nx_ext_disabled() -> ptr
  nx_ext_run(ptr) -> i32
버퍼 = [len: u32 LE][UTF-8 bytes]   (nexa-dir2 ADR-0005와 같은 규약)
```

| 호출 | 입력 | 출력 |
|---|---|---|
| `nx_ext_meta` | — | `{"abi":1,"id","name","settings_prefix","commands":[{id,label:{en,ko?}}],"menus":[{id,label,items:[cmd id]}]}` |
| `nx_ext_settings` | `{"<prefix>key":"원문",…}`(레지스트리가 아는 접두 키만) | `{"bracket":{"rainbow","unmatched","colors":["#RRGGBB"],"max_chars"}}` — 없는 키 = 앱 기본 |
| `nx_ext_disabled` | — | 같은 효과 JSON(끈 상태) |
| `nx_ext_run` | 명령 id | `1` 처리 / `0` 아님 · 편집기 조작은 `nx_editor_op`로 **요청**(호스트가 큐에 모아 호출 뒤 적용) |

- **호출마다 새 인스턴스**(게스트는 상태를 두지 않는다) · 연료 5천만 · 메모리 16 MB · 벽시계 200 ms · 반환 1 MB · 모듈 8 MB · 연속 실패 3회 = 세션 동안 정지.
- 편집기 조작을 **큐**로 한 이유: 호스트 상태(`&mut dyn EditorOps`)를 게스트 호출 안에 빌려주지 않는다(수명·재진입·unsafe 0). 정책 층 명령은 "이동 하나"라 큐로 충분하다.
- 확장이 정하는 것은 **색 층뿐**(`rainbow`·`unmatched`·`colors`·`max_chars`). 쌍 종류·문자열 안·현재 쌍·자동 닫기는 편집 코어 설정(`editor.pair_*` · 51 §13) — 호스트가 덮어쓴다.

### 3-1. ABI v1.1 — 포맷터(09-29 · [95 §5](95-sql-formatter.md))

메타에 `"formatter":{"label":{en,ko?},"sample":"…"}`가 있으면 호스트가 그 확장을 SQL 포맷터로 등록한다(팔레트 · 기본 포맷터 지정 · 미리보기). export `nx_ext_format(ptr) -> ptr`: 입력 `{"text","dialect","options":{format.* 키:값},"settings":{접두 키:값},"preview":bool}` → 출력 `{"text"}` 또는 `{"error"}`. 상한 = 연료 2e9 · 5초 · 입력/반환 1 MB. v1 모듈(포맷터 없음)은 그대로 로드된다(`abi: 1` 유지 · 추가분).

- ★ **미리보기 표식(09-30)**: `"formatter":{…,"marks":[{"key":"ext.<확장>.<키>","mark":"조각"}]}` — 호스트는 그 설정 카드에 "▶ 미리보기 n행"을 붙인다(조각 = 미리보기 결과에서 공백·탭을 지우고 대문자로 바꾼 뒤 처음 포함되는 줄 · `Registry::formatter_marks`). 호스트 내장 표(`app/format.rs PREVIEW_MARKS`)는 **Basic `format.*`만** — 확장 것은 확장이 낸다(사용자 09-30 "kiros33 것은 확장에").
- ★ **버전 규칙(09-30)**: `.wasm`이 바뀌는 커밋마다 **`version`을 올린다** — 세 곳(`extensions/sdk/samples/<확장>/Cargo.toml` · `extensions/<확장>/extension.json` · `extensions/index.json`) → `pwsh scripts/ext-build.ps1 -Only <확장>`(wasm 재빌드 + sha256) → `pwsh scripts/ext-sync-installed.ps1`(이 PC 설치본). 버전이 그대로면 설치본은 "최신"으로 보여 업데이트 버튼이 뜨지 않는다(패널 판정 = `manager::version_newer`).

### 3-2. ABI v1.2 — 프롬프트 변환(10-27 · 148차 · [124 §7·§8](124-insert-sequence.md) · SDK 0.3)

범용 "입력란 → 결과" 확장 축. 메타 `"prompts":[{"id","label":{en,ko?},"placeholder","placeholder_key","hint","key","help":[{"expr","label"}]}]` → 호스트가 prompt id를 명령으로 등록(팔레트 · 키맵 · 메뉴 · 같은 id가 `commands`에 없으면 같은 라벨·키로 병합). 고르면 **호스트가 세션을 든다**(구간·원문 저장 · 라이브 프롬프트 · 교체 · Enter 확정 · Esc 복원 · 되돌리기 한 단계) — 게스트는 순수 함수만.

- export `nx_ext_transform(ptr) -> ptr`: 요청 `{"id","text","n","regions":[[line,text]…],"selection","phase":"live|commit|cancel","lang","doc_path","settings"}` → 응답 `{"values":[…n]}`(apply = regions) · `{"text":…}`(apply = text · 구간을 하나로 재기준 · 원문일 때만) · none · `"error"` · `"rows"`(미리보기 행 · 없으면 호스트가 만든다). commit 때 한 번 더 묻고 적용 · cancel은 알림만.
- SDK = `Prompt::new(id, label, placeholder, hint).with_key().with_placeholder_key().with_help()` · `TransformRequest`(`is_commit` · `is_cancel` · `is_ko`) · `TransformResponse::ok/text/none/err` · trait `Extension::transform`(기본 = 없음) · `SettingDef::text`.
- 한도 = 연료 `TRANSFORM_FUEL` 2e8 · 500 ms · 요청 ≤ 1 MB · 구간 ≤ 256. 게스트 import 추가 없음(필요한 것은 ctx로).
- ★ **행 고르기(10-28 · 153차 · T-447)** = 응답 `rows[]`에 `id`가 있으면 고를 수 있는 행(SDK `Row{text, warn, id}` · `TransformResponse::with_choices(Vec<(id, text)>)`) — ↑↓/클릭으로 선택(목록 선택색 · id 없는 보기 전용 행은 건너뜀 · 거르기로 고른 행이 사라지면 첫 행) · Enter = commit 요청에 `"pick": "<id>"`(SDK `TransformRequest.pick`) · 예 = hello-ext 0.3.0 "Hello: Pick a greeting"(live = apply none + 행 3 · commit + pick = apply text).
- 내장 ↔ wasm 공존 = 같은 id면 wasm이 앞섬(D-197) · 내장 확장의 `default_on`(D-368) = 설치 없이 켜짐 · 삭제 = 끄기.

### 3-3. 설정 접근 — 전용 설정 + 기본 설정 읽기/덮어쓰기(10-27 · 148차 · [D-369](10-decision-record.md))

사용자 10-27 세 지시(SDK 범용 · 전용 설정 + 기본 설정 읽기/수정 · **확장은 본 프로그램에 영향 X**)의 계약.

- **전용 설정** = 메타 `settings`(T-258 · 접두 `ext.<id>.`) — 런타임 레지스트리 층 · ★ 재기동 때 파일 값은 등재 직후 `Settings::adopt_unknown()`으로 승격(로그 "settings: adopted <key> from file").
- **기본 설정 읽기** = 메타 `settings_read:[패턴]`(정확히 · `prefix*`) → 게스트 설정 JSON에 전용 키와 함께 · 그 키가 바뀌면 `on_settings` 재호출(`Registry::reads_key`) · import `nx_setting_get(key, ptr, cap)` = read ∪ write 선언 키만(그 밖 −1).
- **기본 설정 덮어쓰기** = 메타 `settings_write:[패턴]` + import `nx_setting_set(key, val)`(호출당 16개) → 호스트가 선언(`Registry::writable` · 자기 접두는 늘 허용)·레지스트리 검증(`Settings::set_overlay` · 읽기 전용·형식 거절) 뒤 **런타임 overlay 층**에 넣고 그 키를 즉시 적용 · 로그 "[id] setting overlay: key = v (runtime only …)" / "refused: …".
- **격리 원칙** = overlay는 **파일에 저장하지 않는다**(`is_modified` 영향 0 · 설정 창의 사용자 값은 그대로) · 확장이 꺼지거나 내려가면 `clear_overlay(owner)` + 재적용("overlay cleared") · 재귀 상한 3(`ext_overlay_depth`) · 게스트 본문 쓰기 0. 규칙 = [94 §9](94-settings-key-naming-and-location.md).
- 데모 = hello-ext 0.2.0(`settings_read` ui.lang · `settings_write` editor.auto_close_pairs · "Hello: Toggle auto-close pairs (overlay)").
- ★ **능력 요약(10-28 · 151차 · T-448)** = 확장 상세 탭 세부 정보에 5칸 — 명령 · 프롬프트 · 읽는 설정 · 바꾸는 설정(런타임 덮어쓰기 · 끄면 원복) · 파일 동작 — 메타 선언에서 만들고(내장 확장도 같은 선언), wasm은 import도 검사한다(`nx_file_op` · `nx_setting_set` · 선언 없이 덮어쓰기 import면 "거절됨"). D-90 능력 승인(D-372)의 표시 바탕.

### 3-4. 능력 승인 — 2단 설치 · 첫 사용 재확인(10-28 · 152차 · D-90 = D-372 ③)

- **2단 설치** = `manager::stage`(메타 검사 · 내려받기 · sha256 → 메모리 `Staged` · **배치 0**) → 상세 탭 승인 상태(머리줄 "설치하려면 승인하세요 - 이 확장은 다음을 할 수 있습니다:" + 능력 칸 + 배치 파일 + [설치(승인)][취소]) → `ext.approve:<n>` = `commit_staged`(보관·배치·기록) · `ext.reject:<n>` = 버림. 설치 · 업데이트 · 모두 업데이트 · `requires` 자동 설치가 모두 이 길.
- **첫 사용 재확인** = 위험 능력(`nx_setting_set` 설정 덮어쓰기 · `nx_file_op` 파일 동작) 요청은 installed.json `approved`에 그 능력이 없으면 보류 → 상세 탭 "첫 사용 - 이 확장이 지금 다음을 하도록 허용할까요?" + "지금 요청한 동작" + [허용][거부] → `ext.allow_use:<id>` = `approved`에 `settings_write`/`file_ops` 기록 + 보류 요청 적용 · `ext.deny_use:<id>` = 버림.
- **기억 범위** = 그 버전 동안(같은 버전 재설치 = 유지 · 새 버전 설치 = 비움) · 내장 확장(설치 기록 없음)은 늘 허용 · 위험하지 않은 능력(명령 · 프롬프트 · 읽는 설정)은 설치 승인으로 끝.
- 능력 칸의 원천 = §3-3 능력 요약(T-448) — 승인 화면은 wasm 메타를 배치 전에 메모리에서 로드해 만든다.

### 3-5. ABI v1.3 — 상태 있는 확장 · 편집기 쓰기(길 A · 10-28 · D-371 · T-450 · ★ 154차 구현 ✅ = a(인스턴스·편집기 읽기/쓰기) + b(사건 배달))

> **구현 현황(154차-a · [journal 10-27 §15](journal/2026-10-27.md))** — 보존 인스턴스 `Live{Store, Instance}` · import **8**(아래 표 7 + `nx_editor_len`/`text`/`regions`/`replace`/`set_regions`/`nx_ui_status`/`nx_storage_get`/`set` = 표 그대로) · 유휴 회수 = **명령 실행 때 검사**(틱 타이머 아님 · `extensions.stateful_idle_secs` HIDDEN · 기본 300) · storage 뿌리 = 호스트가 `Registry::set_storage_root`로 넣음(= 확장 설치 폴더 `<extensions>/<id>/state.json` · 단위 시험은 뿌리 없음 = storage 꺼짐) · `editor.write` 첫 사용 = D-90 보류 `HeldOp::Edit(n)`(그 회차 요청은 버리고 허용 뒤 "다시 실행") · 상세 탭 능력 칸 3(상태 유지 · 편집기 접근 · 구독 사건) · SDK 0.4 · 샘플 uppercase-selection 0.1.0. **실측(V1-k)** = 적용 = 되돌리기 한 번에 원복 ✓ · 유휴 1초 → 다음 실행 때 "idle instance released" + `nx_ext_init` 재실행 · 세션 카운터 1로 · storage 누적 유지 ✓. **사건 배달(154-b ✅)** = `App::ext_events_tick`(이벤트 루프 · 구독 확장 있을 때만 비교) · edit = 활성 탭 본문 세대 변화 → `extensions.event_debounce_ms`(기본 100 · 0~5000) 뒤 1건 · caret = 구간 변화 즉시 · doc = 탭 open/close/activate(**뷰 탭도 온다 = 의도** · 뷰 탭·저장 전 탭은 path가 빈 글 · 확장이 path로 구분) · `nx_ext_event` 연료 2e7 · 50 ms · **관찰 전용**(처리기가 낸 편집·파일·설정 요청은 버리고 "ignored (events are observe-only)" 로그) · 마스터 스위치 `extensions.events`(on · HIDDEN). 실측(V1-l) = 캐럿 10번 → "caret events: 10" · 20 ms 간격 편집 2번 → edit 사건 1건 · `extensions.events=off` → 사건 0. **편집기 전용 가드(154-b)** = `editor.read/write`를 선언한 확장의 명령은 활성 탭이 뷰 탭이면 실행하지 않고 "<명령>: 편집기 탭에서 실행하세요" · 첫 사용 [허용]/[거부] 뒤 요청이 나온 편집기 탭으로 복귀(`ext_return_tab`).

> 설계 = 개발 154차 초안(10-28). 전제 = D-90 ③(§3-4) · 사용자 원칙 3(SDK 범용 · 전용 설정 + 기본 설정 접근 · **확장은 본 프로그램에 영향 X**).

**원칙(바뀌지 않는 것)**
- **쓰기는 늘 호스트가 적용** — 게스트는 편집 요청을 **큐**에 넣고(호출 안에서는 본문이 바뀌지 않는다) 호출이 끝난 뒤 호스트가 검증(범위 · UTF-8 · 상한)해 **되돌리기 한 묶음**으로 적용(87 §14 데이터 보호 정신 · DB 쓰기는 여전히 0).
- **옵트인** — 메타 `stateful: true`일 때만 인스턴스를 유지(기본 = 호출마다 새 인스턴스 그대로).
- **능력 선언 + 승인** — `editor.read`(본문·구간 읽기 = 선언만) · `editor.write`(위험 = 설치 때 표시 + 첫 사용 재확인 · `approved: ["editor_write"]`) · `events`(비용 = 상세 탭 표시) · `stateful`.
- 상한 = 지금 틀 그대로(호출당 연료·시간 · 인스턴스 메모리 16 MB · 트랩 3회 = 브레이커).

**메타** = `{"abi":1, "stateful":true, "capabilities":["editor.read","editor.write","events"], "events":["edit","caret","doc"], …기존 commands/menus/settings/prompts/settings_read/settings_write}` — `events` 비면 구독 없음 · `edit` = 100 ms 디바운스 + 문서 버전.

**수명(호스트 `WasmExtension`)**
| 때 | 동작 |
|---|---|
| 첫 호출 | `instantiate_and_start` → `nx_ext_init()` 1회(상태 복원 = `nx_storage_get`) · 이후 같은 Store/Instance · 연료는 호출마다 다시 채움 |
| 트랩·시간 초과 | 인스턴스 버림 + 로그 · 다음 호출 때 다시 만들고 `nx_ext_init()` · 3회 = 브레이커 |
| 끄기·내리기·새 판 | 인스턴스 버림(상태는 `storage`에 둔 것만 남음) |
| 유휴 | `extensions.stateful_idle_secs`(기본 300 · 0 = 안 버림 · 39 §3)가 지나면 버림(메모리 회수) |

**import(새 · 전부 `env`)**
| 이름 | 뜻 | 상한·규칙 |
|---|---|---|
| `nx_editor_len() -> i32` | 활성 문서 글자 수 | `editor.read` |
| `nx_editor_text(from, to, ptr, cap) -> i32` | 구간 글(글자 인덱스) → 게스트 버퍼 · 반환 길이(−1 = cap 부족·범위 밖) | `editor.read` · 1 MB |
| `nx_editor_regions(ptr, cap) -> i32` | 구간 목록 JSON `[[a,b],…]` | `editor.read` |
| `nx_editor_replace(from, to, ptr) -> i32` | 교체 요청(큐 · 좌표 = 호출 시작 때 본문 기준 · 호스트가 `replace_many`로 한 번에) · 1 = 접수 | `editor.write` · 호출당 256건 · 총 1 MB · 겹치면 전부 거절 |
| `nx_editor_set_regions(ptr) -> i32` | 구간/캐럿 설정 요청(큐 · 교체 적용 뒤 좌표) | `editor.write` |
| `nx_ui_status(ptr)` | 상태줄 글 | 호출당 1 |
| `nx_storage_get(ptr, cap) -> i32` / `nx_storage_set(ptr) -> i32` | 확장 전용 상태 JSON(`<root>/<id>/state.json` · 64 KB) | `stateful`만 |

**export(새)** = `nx_ext_init()`((재)인스턴스화 뒤 1회) · `nx_ext_event(ptr) -> i32`(구독한 사건 `{"kind":"edit","doc","version"}` · `{"kind":"caret","regions"}` · `{"kind":"doc","what":"open|close|activate","path"}` · 반환 = 처리 여부) · 기존 `nx_ext_run/transform/format/settings/disabled`는 그대로(stateful이면 같은 인스턴스에서).

**보이는 범위(T-587 · 346f7f6a · 12-31 · ABI 판 1 그대로)** = 본문이 설정 `extensions.view_chars`(기본 30000 · 0 = 끔 · 최대 1048576) 글자 이상이면 앱이 확장에 **보이는 범위**를 준다 — `nx_host_get` 종류 2 → `{"from":a,"to":b}`(글자 인덱스 · 줄 경계 · 위아래 50줄 여유 · 아직 그리지 않았으면 빈 범위 0,0) · SDK `query::VIEW` · `Editor::view()` · `parse_view`. 새 사건 `{"kind":"view","doc":…,"from":…,"to":…}` = 큰 문서에서 보이는 범위가 바뀌면 `extensions.event_debounce_ms` 뒤 한 번(편집 사건이 기다리는 동안에는 보내지 않는다 · `events` 에 `view` 를 적은 확장에만). 예제 highlight-todo 0.2.0 = 범위를 받으면 그 범위만 훑고 `view` 사건에서 다시 계산한다. 문턱 미만 문서는 종전대로(범위 없음 = 전체). **창 스냅샷(765e2f6a · 12-31)** = 큰 문서에서 `view` 를 구독한 확장에는 사건 때 본문 전체가 아니라 **보이는 범위의 글만** 뜬다 — `nx_editor_len` 은 문서 전체 길이 그대로 · `nx_editor_text` 는 창 안만(밖 = -1) · 장식 좌표는 문서 기준 그대로. 그래서 100만 글자(2^20)를 넘는 문서에서도 그런 확장의 장식이 된다. `view` 를 구독하지 않는 확장은 종전대로(전체 스냅샷 · 2^20 초과면 본문을 주지 않는다) · 명령 길은 종전대로 전체 스냅샷 복사(보이는 범위 값만 더 받는다). 남음 = 명령 길의 전체 복사 · 구독하지 않는 확장의 2^20 한계 · 여유 줄 50 은 상수.

**SDK 0.4** = `Editor`: `len()` · `text(from, to)` · `regions()` · `replace(from, to, &str)`(큐) · `set_regions(&[…])`(큐) · `status(&str)` / `Extension`: `fn init()` · `fn on_event(&Event) -> bool` · `Meta { stateful, capabilities, events }` / `storage::get()` · `storage::set(&str)` / 샘플 `uppercase-selection` = 명령 "Upper: Uppercase selection"(구간 읽기 → 대문자 교체 한 묶음) · `stateful` 카운터("uppercased N times" 상태줄 · storage 보존) · `events: ["caret"]` 캐럿 사건 수 로그(디바운스 확인).

**호스트 코드 지도** = `wasm.rs`(`stateful` 메타 · 보존 인스턴스 `RefCell<Option<(Store, Instance)>>` · HostCtx는 호출마다 교체 · import 7 · `edit_ops` 큐 · 트랩 때 버림 · `nx_ext_init` · 유휴 = `Registry::reap_idle(now)`) · `mod.rs`(trait `init/on_event/take_edit_ops/stateful/capabilities` · `EditorOps`에 `text/len/regions/replace_many/set_regions` — nexa-ctl `TextBox` 위에 얇게) · `app/extensions.rs`(명령 뒤 `drain_edit_ops` → 검증 → `begin_undo_group` + `replace_many` + `set_regions_pub` + `end_undo_group` · 그 탭 하나에만 · 다른 탭이면 버림 · `editor.write` 첫 사용 = D-90 보류 경로 재사용 · 사건 = 변경 기록(버전) 100 ms 디바운스 · 구독 확장에만) · 상세 탭 능력 칸에 `stateful` · `events` · `editor.write`.

**순서(T-450)** = ✅ ① 문서(이 절 · 68 §2 · 50 §4 · 39 §3) ✅ ② 호스트 인스턴스 유지 + import/export + 상한 + 유휴 회수 ✅ ③ SDK 0.4 + 샘플 + ext-build ✅ ④ D-90 연동(`editor.write` 첫 사용) + 상세 탭 칸(154차-a) ✅ ⑤ 사건 배달 + V1-k·l(154-b)(대문자 변환 · 되돌리기 1단계 · 트랩 복구 · 유휴 회수 · 사건 디바운스).

**보류·위험** = 사건은 구독한 확장에만 · 디바운스(키 입력마다 wasm 호출이 늘면 편집기 지연 · 마스터 스위치 `extensions.events`) · 겹치는/좌표 밖 교체 요청은 **전부 거절**(부분 적용 없음) + 로그 · 상태 파일은 확장 전용 폴더 안(설정·프로필·볼트와 격리).

### 3-6. ABI v1.4 — 장식(12-06 · T-166 ② · [131](131-ext-decorations.md) · ✅ 5284c0da · nexa-ui 52c5d57)

- **판** = `abi:1` 유지 + 추가분(v1.1~1.3과 같은 관례 · 131 §8 h).
- **import(새)** = `nx_editor_decorate(ptr) -> i32` — 길이 접두 JSON `{"key","style":"fill|underline|squiggly|outline","color","regions":[[a,b],…]}` · 반환 1 = 큐 · 0 = 거절 · 층 이름 = `<확장 id>:<key>`(영숫자 · `_` `-` `.` · 32자) · `regions` 빈 배열 = 층 삭제 · 색 = 이름표(`accent` · `warn` · `danger` · `ok` · `muted` · `comment` · `string` · `keyword` · `number` · `function` · `type` · 모르는 이름 = `accent` · 알파 생략 = 0x47) 또는 `#rrggbb[aa]` · 호출당 16 · 256 KB.
- **능력** = `editor.decorate`(메타 `capabilities` · 선언 없이 import만 있으면 로드 거부 · 첫 사용 재확인 없음 = 설치 동의 창 편집기 칸에 "decorate" · 131 §8 d).
- **사건의 예외** = 사건 처리기는 관찰 전용(§3-5)이지만 **장식 요청만 통과** · `edit` · `doc` activate 사건은 `editor.read` + `editor.decorate`를 함께 선언한 확장에 본문 스냅샷(1 MB 글자 이하)을 준다 · `caret` = 장식 요청은 받되 스냅샷 없음 · `doc` open · close = 장식 요청 버림(활성 문서가 아닐 수 있다).
- **적용** = 호출이 끝난 뒤 `ext_apply_decos`(편집 요청보다 먼저) · 상한 넘침 = 그 확장의 전 층 합에서 남은 몫만큼 앞에서부터 · 확장 끔 · 지움 · dev 리로드 = 그 확장의 층을 전 탭에서 지움(`ext_prune_decos`).
- **SDK 0.5** = `Editor::decorate(key, Deco, color, regions)` · `clear_decorations` · `deco_json` · 예제 `samples/highlight-todo`(패키지 `extensions/highlight-todo` 0.1.0).

## 4. SDK 구성(`extensions/sdk/`)

```
extensions/sdk/
  Cargo.toml                 [workspace] nexa-ext-sdk · samples/* · release = opt "z" + lto + panic abort + strip
  .cargo/config.toml         [build] target = "wasm32-unknown-unknown"
  nexa-ext-sdk/              SDK(의존 0): json.rs(값·파서·직렬화) · lib.rs(Meta/Command/Menu/Label · Effect/BracketEffect ·
                             Settings(get/flag/int) · Editor(op) · log · trait Extension · export_extension! · buf)
  samples/hello-ext/         최소 샘플(명령 1 · 로그)
  samples/rainbow-pairs/     Rainbow Pairs 정책 층(앱 rainbow_pairs.rs와 같은 동작 · 시험 1)
  samples/insert-sequence/   프롬프트 변환 샘플 0.1.0(ABI v1.2 · nsql-seq path 의존 · 내장 Insert Sequence 대체)
  (hello-ext = 0.2.0 · 설정 읽기/overlay 데모 · SDK = 0.3)
```

**새 확장 만들기**(외부 개발자 순서):
1. `rustup target add wasm32-unknown-unknown` · 이 폴더를 복사하거나 `samples/hello-ext`를 복제해 `Cargo.toml`의 이름·버전을 바꾼다(`crate-type = ["cdylib"]` · `nexa-ext-sdk` 의존).
2. `impl Extension for MyExt { meta · on_settings · run }` + `nexa_ext_sdk::export_extension!(MyExt);`.
3. `cargo build --release` → `target/wasm32-unknown-unknown/release/<crate>.wasm`(호스트 테스트는 `cargo test --target <host triple>` — SDK의 호스트 목 import).
4. 패키지 폴더 `<id>/`에 `.wasm` + `extension.json`(`kind: "wasm"` · `files[] = {path, sha256}` · `settings_prefix`) · 저장소 `index.json`에 한 줄.
5. 앱: Extension Manager ▸ Add Repository(폴더 또는 URL) → Install → 즉시 로드(재시작 없음).

**우리 저장소 빌드/배치**: `scripts/ext-build.ps1` / `scripts/ext-build.sh`(`cargo build --release` → `extensions/<pkg>/<file>.wasm` 복사 → sha256 계산 → `extension.json` 갱신).

## 5. Rainbow Pairs를 SDK 위에 — 소스 · 산출물 · 업로드

- 소스: [`extensions/sdk/samples/rainbow-pairs/src/lib.rs`](../extensions/sdk/samples/rainbow-pairs/src/lib.rs) — 앱의 [`rainbow_pairs.rs`](../crates/nexa-sql/src/extensions/rainbow_pairs.rs)와 1:1(메타 6명령 + 메뉴 · `on_settings` = `ext.rainbow_pairs.enabled/unmatched/colors/max_kb` → 색 층 · `disabled` = 색 없음 · `run` = `Editor` op). 차이 하나 = 사용자 색 목록의 `contrast_order` 재배열은 앱(내장)만 한다(WASM 판은 적은 순서 · 필요하면 SDK에 옮긴다).
- 산출물: `extensions/rainbow-pairs/rainbow_pairs.wasm` **76,228 B**(hello 64,244 B — std `fmt`가 대부분 · `wasm-opt -Oz`로 20~30 % 더 줄일 수 있다 · 후속).
- 업로드(배포) 두 길:
  1. **저장소 폴더**(지금): `extensions/rainbow-pairs/extension.json`(kind `wasm` · 1.1.0 · sha256) + `index.json` → `main` 병합 = raw URL 배포. 앱이 소스 트리에서 돌면 그 폴더를 직접 읽는다(네트워크 0).
  2. **GitHub Releases 자산**: `files[].url`에 절대 URL(`https://github.com/SosomLab/nexa-sql/releases/download/ext-rainbow-pairs-1.1.0/rainbow_pairs.wasm`)을 적으면 매니저가 그 URL을 GET한다(`path`는 보관 이름) — 큰 파일·버전별 자산에 적합. 서명(D-89)은 후속.
- 내장판과의 관계: 같은 id `rainbow-pairs` → WASM이 로드되면 레지스트리가 **내장을 가린다**(`Registry::active_indices`) · 로드 실패(손상·ABI 불일치·연료 초과)면 로그에 남기고 내장이 그대로 산다(폴백) · 삭제하면 내장 복귀(설치 기록이 없으면 내장도 꺼진 상태 = 종전 규칙).

## 6. 내려받아 적용하는 흐름(런타임 상세)

```
Install(팔레트/패널/뷰 탭)
  → manager::install_traced: extension.json GET → kind 검사(wasm = .wasm 파일 필수) → 파일마다 GET → sha256 비교(불일치 = 거부)
    → <설정>/extensions/<id>/<ver>/<file> 보관(+ extension.json 사본) → installed.json 기록
  → App::apply_extensions
    → installed() 중 kind = wasm → wasm_module_path(root,id,ver) → Registry::sync_wasm(want)
      · 새 것: WasmExtension::load_file — 8 MB 상한 · wasmi Module::new(검증·컴파일) · nx_ext_meta 1회(abi == 1 · id == 설치 id) · 명령/메뉴 표
      · 사라진 것: 레지스트리에서 내림 · 같은 것: 그대로(경로·id 비교)
    → on_settings(접두 키 JSON) → 효과 → 편집기 전 탭 · menu_extras · 팔레트/키맵은 id 문자열로 연결
Run(명령) → Registry::run → owner(WASM 우선) → nx_ext_run → op 큐 → EditorOps 적용
```

- 로그(개발자 모드 `ext` 층 + 일반 로그): `wasm extension loaded: rainbow-pairs Rainbow Pairs (6 commands · N ms · <경로>)` · 실패 = `load failed — <이유> (builtin fallback if any)` · 게스트 `nx_log` 줄 = `[id] …`.
- 실패 격리: 트랩·연료·시간 초과 = 그 호출만 실패(효과 = 기본값 · 명령 = 미처리) · 연속 3회 = 정지(`notes`에 남김) · 다시 설치/앱 재시작으로 초기화.
- 네트워크 규칙(26 §8): 설치 때만 GET(파일마다 1회) · 자동 갱신 없음 · 실패 재시도 없음 — 종전 매니저 그대로.

## 7. 호스트 쪽 변경(코드 지도)

| 파일 | 변경 |
|---|---|
| `extensions/mod.rs` | `Label { Msg · Text(en, ko) }` · `Command.id: String` · 트레이트 `id/name/settings_prefix -> &str` · `is_wasm`/`as_wasm` · `Registry::sync_wasm/ids/wasm_ids/active_indices/take_wasm_notes` · `wasm_module_path` · 시험 `install_load_replace_and_unload_wasm_package` |
| `extensions/wasm.rs`(신설) | `WasmExtension`(load · call_buf/call · 연료/메모리/시간/브레이커 · op 큐) · `effect_from_json` · `settings_json` · 시험 2(실제 `.wasm` 로드) |
| `extensions/manager.rs` | `kind = wasm` 설치 허용(`.wasm` 파일 필수 · `process`는 여전히 거부) · `installed_meta_in` · `files[].url` |
| `main.rs` | `apply_extensions` 첫머리에서 설치 목록 → `sync_wasm` → 로그 · `ids()` |
| `Cargo.toml` | `wasmi = "1.1"`(DR-3 원장 · 10 §3) · `exclude = ["extensions/sdk"]` |
| `nsql-settings` | `Settings::from_text` 공개(시험) |

## 8. 실측(Windows · 09-23)

| 항목 | 값 |
|---|---|
| `.wasm` 크기 | rainbow-pairs 76,228 B · hello 64,244 B |
| 게스트 빌드 | 2.3 s(증분 · SDK 워크스페이스 · opt "z" + lto) |
| 로드(검증·컴파일·메타 1회) | 시험에서 ms 단위(로그 줄에 실측 기록 · §6) |
| 앱 크기 증가(wasmi + 런타임) | GUI 10.41 MiB(10,915,840 · 96차) → **12.08 MiB(12,663,296)** = **+1.67 MiB**(예상 0.6 MB의 약 3배 — wasmi 1.1 인터프리터 + 검증기 + `wasmi_ir` · LTO fat에서도 남는 몫 · 예산 30 MB 안 · 26 §7 인벤토리 다음 측정에 반영) · 이어 IntelliSense/아웃라인(76) +163 KB → 12.24 MiB(12,830,208) |
| 호출 | 인스턴스 생성 + JSON ≈ 0.1~0.3 ms(정책 층) — 페인트 핫 패스에는 부르지 않는다(50 §11 P-1) |

## 9. 남은 것(후속 · T-118 갱신)

1. **설정 스키마 동적 등록** — 지금 `ext.rainbow_pairs.*`는 앱 레지스트리에 있어 되지만, 새 확장의 `foo.*` 키는 설정 창에 안 보인다(값은 `settings.conf`에 쓰면 게스트가 받는다). 메타 `settings:[{key,kind,default,label,desc}]` → 런타임 레지스트리 층 + 설정 창 분류.
   - ✅ **10-27 146차 win(T-258)** = 메타 `settings`(SDK `SettingDef`) → 런타임 레지스트리 층 · 설정 창 분류 = 확장 이름 · `Settings::get`·게스트 설정 JSON에 동적 항목 포함 · `ext.*` 어느 키든 바뀌면 그 확장 재적용 · 한계 = CLI `nsql config`는 동적 키를 모름(`UnknownKey`)
2. **동적 명령 라벨·키맵** — 앱 키맵 표(`COMMANDS`)에 없는 새 id는 팔레트에 라벨이 없다(우클릭 메뉴는 메타 라벨로 보임). 팔레트/키맵을 레지스트리 조회로.
   - ✅ **10-27 146차 win** = 팔레트에 확장 명령 "<확장 이름>: <명령>"(메타 라벨에 `:`가 있으면 그대로) + 메타 `commands[].key` 기본 단축키(키맵 동적 표 · 메뉴에 표시) · ★ 함께 고친 결함 = `ext.*` 명령 id가 `ext_pick`으로 빠져 실행 안 되던 것(`owner_of`면 실행) · 후속 = `key.<ext id>` 사용자 지정
   - ✅ **10-28 149차 win** = 메타 `commands[].key`의 기본 키를 사용자가 바꿀 수 있다 — 설정 `key.<명령 id>`가 그 확장 분류에 동적 등재(비우면 기본 · `none` = 없음 · [94 §6-4](94-settings-key-naming-and-location.md)) · 편집 메뉴·팔레트의 단축키 표시도 동적 명령까지(`sync_menu_shortcuts`) · 내장 확장도 같은 길(Insert Sequence = `commands()`·`settings_defs()` 선언).
3. **개발 모드** — 설정 `extensions.dev_dir` 폴더의 `.wasm`을 매니저 없이 로드 · 파일 변경 감시 핫 리로드 · `nsql ext check <dir>`(메타·sha256·ABI 검사) · `nsql ext pack`.
   - ✅ **10-27 146차 win**(일부) = `extensions.dev_dir`의 `*.wasm`을 설치 없이 로드(같은 id 설치본 대체) · 남은 것 = 파일 변경 감시 핫 리로드 · `nsql ext check/pack`(CLI에 wasm 없음) → ✅ 11-05(nsql-ext · check/pack/verify/list · journal 11-05 §3) · ✅ 11-05 핫 리로드(포커스 복귀 · `extensions.dev_reload` · journal 11-05 §4)
4. **서명(D-89) · 능력 승인(D-90)** — ★ **12-05 색인 지문 ✅(4fff48fa · T-166 ①)** = 색인 행 `packages[].sha256`(선택) = `extension.json`의 지문(`nsql_ext::meta_digest` · 줄 끝 LF로 맞춘 SHA-256 = Windows CRLF 체크아웃에서도 같은 값) · 꼴이 틀리면(64자 소문자 16진 아님) 색인 파싱 거절 · 설치 1단(`stage_traced`)이 받은 메타와 견주고 다르면 거부 + 추적 줄 · 없으면 건너뜀(옛 색인 호환 · 옛 앱은 모르는 키 무시) · `nsql ext pack`이 적고 `nsql ext check`가 견줌(`IndexMismatch`) → 사슬 = 색인 → 메타 → 파일(`files[].sha256`) · 한계 = 색인 자체의 진위(`index.sig`)는 앱이 아직 검증하지 않음(아래) · 드라이버 색인(`drivers/index.json`)은 지문 없음 — 인덱스 서명 · 매니페스트 `capabilities` — 능력 승인 ✅ D-372 · §3-4 · 인덱스 서명 = D-373 구현 대기 → 검증 도구 ✅ 11-05(`nsql ext verify --pub` · `index.sig` 사이드카) · 앱 내 검증·공개키 내장 = 사용자 지시 때 (11-01 정합) · (이력 09-23 = 지금 표면은 편집기 이동뿐이라 승인 대상이 없다).
5. **API 확장(50 §12 규칙대로)** — 문서 읽기/데코레이션/결과 후처리는 필요해질 때 `EditorOps`+import 한 쌍씩 · 페인트 때 게스트를 부르지 않는다. ▶ 데코레이션 설계 = [131](131-ext-decorations.md)(12-06 초안 · v1.4 = `abi:1` 유지 + 추가분)
6. **프로세스 종류**(T-118 ④ · 격리 선택) · `wasm-opt` 크기 축소 · WIT/컴포넌트 모델은 수요 시.

## 10. 결정

| # | 결정 | 상태 |
|---|---|---|
| D-87 | 코드 확장 실행 방식 = **① WASM(`wasmi`)** | ✅ 구현(09-23 · 사용자 요구로 확정) |
| D-197 | WASM 확장이 내장 확장과 같은 id면 **WASM이 대체 · 내장은 폴백** | ✅ |
| D-198 | ABI v1 = 버퍼+JSON(WIT 없음) · 게스트 상태 없음 · 편집기 조작은 op 큐 | ✅ |
| D-199 | 배포 채널 = 저장소 폴더(기본) + Releases 자산(`files[].url`) · 둘 다 sha256 필수 | ✅ |
| D-368 | 내장(builtin) 확장 = 설치 없이 기본 켜짐 · 끄기만(Insert Sequence) | ✅ 사용자 10-27 |
| D-369 | 확장의 기본 설정 수정 = **런타임 overlay만**(선언 · 검증 · 파일 저장 0 · 끄면 원복) | ✅ 사용자 10-27 |
