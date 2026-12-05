# extensions/ — Nexa SQL 확장 저장소 루트(공식) · 메타 형식 v1

이 폴더가 **기본 확장 저장소의 루트**다(사용자 09-17 "별도 저장소 없이 nexa-sql 아래 extensions/ 폴더를 루트로"). 앱은
소스 트리에서 실행하면 이 폴더를, 설치본에서는 `https://raw.githubusercontent.com/SosomLab/nexa-sql/main/extensions`를
같은 구조로 읽는다. 사용자는 **같은 구조의 폴더/URL**을 "Extension Manager: Add Repository"로 더할 수 있다.
설계 전문 = [docs/50 §10](../docs/50-extension-system.md).

```
<root>/
  index.json                 ← 루트 메타: 패키지 폴더 식별(무엇이 있나)
  <package-dir>/
    extension.json           ← 패키지 메타: 설치에 필요한 것(파일 · sha256 · 배치 경로 · 종류)
    <files…>                 ← extension.json의 files[].path
```

## index.json (루트 메타)

| 키 | 필수 | 뜻 |
|---|---|---|
| `format` | ✓ | 메타 형식 버전. 지금은 `1`(다르면 저장소 전체 거부) |
| `name` | | 저장소 표시 이름 |
| `packages[]` | ✓ | 패키지 요약 목록 — 매니저의 "Install Extension" 텍스트 메뉴가 이 줄로 만들어진다 |
| `packages[].id` | ✓ | 확장 id(소문자·숫자·`-`) · 설치 폴더 이름 · 설정 `extensions.disabled` 항목 |
| `packages[].dir` | | 패키지 폴더 이름(비면 id) · `..`/경로 구분자 금지 |
| `packages[].name` | ✓ | 표시 이름 |
| `packages[].version` | ✓ | 버전(semver 문자열) |
| `packages[].kind` | ✓ | `builtin` · `data` · `wasm` · `process`(아래) |
| `packages[].summary` | | 한 줄 설명(메뉴에 그대로) |
| `packages[].sha256` | | 그 패키지 `extension.json`의 지문(줄 끝을 LF로 맞춘 SHA-256 · 소문자 16진 64자) — 있으면 설치 때 받은 메타가 이것과 다를 때 설치를 거부한다(색인 → 메타 → 파일 사슬 · `nsql ext pack`이 적고 `nsql ext check`가 견준다 · 없으면 검사 안 함 = 옛 색인 호환) |

## extension.json (패키지 메타)

| 키 | 필수 | 뜻 |
|---|---|---|
| `format` | ✓ | `1` |
| `id` · `name` · `version` · `kind` · `summary` | ✓ | `id` · `name` · `version` · `kind`는 index.json과 같아야 한다(`id`가 다르면 설치 거부 · `summary`는 index.json 쪽이 메뉴 한 줄이라 달라도 됨 · `nsql ext check`가 판정) |
| `description` | | 긴 설명 |
| `author` · `license` · `homepage` | | 표시용 |
| `min_app` | | 필요한 최소 앱 버전 · 설치 때 비교(앱이 더 낮으면 거부 "needs app X or newer" · 11-05) |
| `platforms[]` | | `windows` · `macos` · `linux` — 비면 전부. 이 OS가 없으면 설치 거부 |
| `requires[]` | | 먼저 있어야 하는 확장 id(지금은 표시만 · 자동 설치는 후속) |
| `settings_prefix` | | 이 확장이 읽는 설정 키 접두(예 `rainbowpair.`) — 설정 창 "Extensions ▸ <이름>" 분류와 짝 |
| `files[]` | data | 설치 파일 목록 |
| `files[].path` | ✓ | 패키지 폴더 안 상대 경로(`..` · 절대 경로 · 드라이브 금지) |
| `files[].sha256` | ✓ | 파일의 SHA-256(소문자 16진) — 불일치면 설치 거부 |
| `files[].dest` | | 설정 폴더 기준 배치 경로(예 `Packages/Foo/foo.sublime-syntax`) · 비면 보관만 |
| `messages.install` | | 설치 뒤 상태줄/로그에 보여 줄 안내문 |

## 종류(kind)

| kind | 뜻 | 설치가 하는 일 |
|---|---|---|
| `builtin` | 앱에 컴파일된 in-process 확장(예 Rainbow Pairs · Insert Sequence) | 파일 없음 · **설치 = 켜기 + 설정 분류 표시**(`installed.json` 기록) · 삭제 = 끄기 + 분류 숨김 · 끄기/켜기 = `extensions.disabled` |
| `data` | 문법 · 테마 · 스니펫 · 키맵 같은 **파일 패키지** | `files[]`를 sha256 검증 뒤 `<설정 폴더>/extensions/<id>/<version>/`에 보관하고 `dest`에 배치 · `installed.json`에 기록(삭제 때 되감기) |
| `wasm` | **SDK로 만든 `.wasm` 코드 확장**([docs/75](../docs/75-extension-sdk-and-dynamic-loading.md) · ABI v1) | `files[]`의 `.wasm`을 sha256 검증 뒤 보관하고 `installed.json` 기록 → 앱이 즉시 `wasmi`로 로드(연료·메모리·시간 상한 · 재시작 없음) · **같은 id의 내장 확장을 대체**(로드 실패 = 내장 폴백) · 삭제 = 내림 + 내장 복귀 |
| `process` | 프로세스 확장(docs/50 §2 · T-118 ④) | **아직 설치 불가**(거부 메시지) |

**포맷터 확장**(ABI v1.1 · docs/95): `kind: "wasm"`이면서 메타에 `formatter`를 내면 앱의 SQL 포맷터 목록에 오른다(Shift+Alt+F 기본 포맷터로 지정 가능 · 미리보기). 예 = `sql-formatter-kiros33`.

**프롬프트 확장**(ABI v1.2 · docs/75 §3-2): 메타에 `prompts`를 내고 `transform`을 구현하면 앱이 입력란(라이브 프롬프트)·구간·교체·확정/취소·되돌리기를 맡고, 확장은 입력 → 값(또는 글)만 돌려준다. 예 = `insert-sequence`(내장 Insert Sequence와 같은 id · 설치하면 대체 · 삭제하면 내장 복귀).

**설정 접근**(docs/75 §3-3 · D-369): 전용 설정 = 메타 `settings`(접두 `ext.<id>.`) · 기본 설정 읽기 = `settings_read:[키 또는 접두*]` · 덮어쓰기 = `settings_write:[…]` + `nx_setting_set` — **실행 중에만 덮어쓰는 overlay**(파일 저장 없음 · 확장을 끄면 원래 값). 예 = `hello-ext` 0.2.0.

**공식 패키지(7)**: `rainbow-pairs` 1.1.2 · `hello-ext` 0.3.0 · `sql-formatter-kiros33` 1.3.7 · `project-explorer-menus` 0.2.1 · `insert-sequence` 0.1.1 · `uppercase-selection` 0.1.0 · `highlight-todo` 0.1.0(12-06 · 장식 API 예제 = 본문의 `TODO` · `FIXME` · `XXX`를 표시 · ABI v1.4 · 능력 `editor.read` · `editor.decorate` · `events` · [docs/131](../docs/131-ext-decorations.md)).

`files[].url`(선택 · `https://` 절대 URL): 있으면 패키지 폴더 대신 그 주소에서 받는다 — **GitHub Releases 자산**에 두는 큰 파일용(`path`는 보관 이름 · sha256은 그대로 필수).

## SDK로 확장 만들기(요약 · 자세히 = docs/75 §4)

`extensions/sdk/`가 게스트 작업 공간이다: `nexa-ext-sdk`(의존 0) + `samples/hello-ext`(최소) + `samples/rainbow-pairs`(공식 패키지의 소스). `impl Extension for MyExt { meta · on_settings · run }` + `export_extension!(MyExt)` → `cargo build --release`(타깃 = `wasm32-unknown-unknown`) → `.wasm` + `extension.json`(`kind: "wasm"` · `files[] = {path, sha256}`) + `index.json` 한 줄. 우리 저장소는 `scripts/ext-build.ps1`/`.sh`가 빌드·복사·sha256 갱신을 한 번에 한다.

## 설치본 위치(사용자 설정 폴더)

```
<설정 폴더>/extensions/<id>/installed.json       ← id · name · version · kind · placed[](배치한 dest 목록)
<설정 폴더>/extensions/<id>/<version>/…          ← 보관 사본(+ extension.json)
<설정 폴더>/<dest>                                ← 배치 파일(예 Packages/…)
```

## 저장소 주소 표기

| 입력 | 앱이 읽는 주소 |
|---|---|
| `https://github.com/SosomLab/nexa-sql/extensions` | `https://raw.githubusercontent.com/SosomLab/nexa-sql/main/extensions`(브랜치 `main` 가정) |
| `https://github.com/SosomLab/nexa-sql/tree/main/extensions` | 같음 |
| `https://raw.githubusercontent.com/…/extensions` | 그대로 |
| `/path/to/folder` | 로컬 폴더 |

기본 저장소 = 설정 `extensions.default_repository`(기본값 위 raw 주소). **소스 트리에서 실행하면** 체크아웃의 `extensions/` 폴더를 대신 읽는다(네트워크 0 · push 전에도 같은 메타).

## 사용 순서(처음 한 번)

1. 명령 팔레트(⌘⇧P / Ctrl+Shift+P) → **`Extension Manager: Enable Extension Manager`** — 설정 `extensions.enabled=on`. 이때부터 관리자 명령이 저장소를 읽는다(명령을 실행할 때만 · 자동 조회 없음).
2. `Extension Manager: Install Extension` → 기본 저장소 index.json의 미설치 패키지 목록 → **Rainbow Pairs 1.1.0 (wasm)** 선택 → `rainbow_pairs.wasm` 내려받기(소스 트리에서는 폴더 복사) · sha256 검증 · 보관 · `installed.json` 기록 → 로그 "wasm extension loaded: rainbow-pairs …" → 상태줄 안내문.
3. 설치 즉시 켜진다: 괄호·인용부호 깊이 색 · 우클릭 "괄호 이동 ▸" · Ctrl+Alt+, . [ ] · 편집 메뉴 4항목 — 이제 **내려받은 WASM 모듈**이 정책 층을 맡고 앱의 내장판은 폴백이다.
4. 설정: Preferences → 그룹 **Extensions ▸ Rainbow Pairs** — `rainbowpair.enabled/unmatched/colors/contrast_order/max_kb`(색 층). 쌍 종류·문자열 안·현재 쌍 밑줄·자동 닫기는 **편집 코어 설정** Preferences ▸ Editor(`editor.pair_kinds`·`pair_in_strings`·`pair_match`·`auto_close_pairs` · 09-23). 바꾸면 즉시 전 탭 반영.

> **단계별 테스트 안내**(설치 전/후 효과 · GitHub 원격 강제 · 실패 경로 · `data` 패키지 로컬 시험) = [docs/50 §13](../docs/50-extension-system.md).
5. 잠시 끄기 = `Extension Manager: Disable Extension`(설정 분류도 숨김) · 되돌리기 = `Enable Extension` · 없애기 = `Remove Extension`(기록 삭제 · 효과 off · 분류 숨김 · 다시 Install 가능).

## 매니저 명령(명령 팔레트 · Sublime "Package Control: …" 표기)

`Extension Manager: Enable Extension Manager`(최초 1회) · `Install Extension` · `Remove Extension` · `List Extensions` · `Enable Extension` · `Disable Extension` ·
`Add Repository`(루트 URL/폴더 입력 · index.json이 읽히면 등록) · `List Repositories` · `Remove Repository`.
설정 = `extensions.enabled` · `extensions.default_repository` · `extensions.repositories`(추가 저장소 · 쉼표) · `extensions.disabled`(끈 확장 id · 쉼표).

## 도구 `nsql ext`

- `nsql ext check <dir>` = 패키지 폴더 또는 저장소 루트 검사(extension.json · 파일 · sha256 · wasm 매직 · id/버전/플랫폼/`min_app` 꼴 · 색인 행 일치) · 문제가 하나라도 있으면 종료 코드 1.
- `nsql ext pack <dir> [--index <root>]` = `files[].sha256` 재계산 + index.json 행(name · version · kind · **sha256** = 메타 지문) 갱신 · 없으면 추가(원문 서식 보존 · 기본 = 부모 폴더에 index.json이 있으면 그것).
- `nsql ext verify <dir|url> [--pub <a.pub>]...` = `--pub` 키로 `index.sig` 검증 뒤 모든 패키지 검사(`--pub`가 없으면 서명은 건너뛰고 패키지만).
- `nsql ext list [<dir|url>]` = 저장소의 패키지 목록(기본 = `extensions.default_repository`).
- **`index.sig`**(index.json 옆 사이드카 · 한 줄) = `ed25519 <key-id> <hex128>` · 만들기 = `nexa-license-tool sign-file index.json --key <봉투>`(서명 생성은 이 도구 밖 · `nsql ext`는 검증만).

## 패키지 추가 절차(공식 저장소)

1. `extensions/<id>/` 폴더에 파일과 `extension.json`을 둔다(sha256은 `shasum -a 256 <file>` / `Get-FileHash`).
2. `index.json`의 `packages[]`에 요약 한 줄을 더한다.
3. PR — 앱은 `main`의 raw URL을 읽으므로 병합 즉시 배포된다(자동 갱신 없음 · 사용자가 Install/Upgrade를 누를 때 읽음).
