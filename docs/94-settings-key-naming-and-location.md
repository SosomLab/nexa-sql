# 94. 설정 키 이름 체계 — 위치 연계 · 길이 · 1레벨/멀티레벨 · 동의어(2026-09-28 · 102차 끝 3 win · 📐 안 + 부품 구현)

> 사용자 09-28: *"변수 전체 이름(`.`을 포함한 계층 전체)이 설정이 있는 위치와 연결이 잘 되지 않아 찾기 어렵다 · 목적/기능 단위 이름이라면 위치 정보도 연계하거나 체계를 바꿔라 · 두 정보가 상충하면 좋은 방안을 설계해 추천 · 성능·속도·기능에 문제가 없다면 이름이 의미와 직관적으로 연결되고 길이는 최소 · IntelliJ·VS Code·DBeaver·Sublime 체계를 다시 조사해 1레벨(Sublime식)인지 멀티레벨인지 추천 · 동일 의미의 여러 이름이 있는지 검토"*.
> 원천 = `nsql-settings::REGISTRY`(498키 · 46 접두 · 27 카테고리 = 09-28 집계 · 11-01 현재 REGISTRY 약 776키 · 접두 60 · `cat:` 분류 46 — 셈법 = `REGISTRY` 배열 안 `key: "…"` 줄 수 · 첫 `.` 앞 접두 고유 수 · `cat: Msg::Cat*` 고유 수 · 확장 동적 등록 키 제외 · 11-01 정합) · [24](24-settings-and-vscode-analysis.md) · [78](78-settings-reorganization.md)(카테고리 재편 안 · T-186) · 설정 창 `prefs_win.rs`.

## 0. 결론 여섯 줄

1. **2레벨 `<카테고리 접두>.<이름>`을 유지·강화한다** — Sublime식 1레벨(flat)은 키 500개에서 충돌·검색 잡음·묶음 불가로 부적합, 3레벨 이상은 길이만 는다(§4).
2. **위치 연계 = "접두 ↔ 설정 창 카테고리 1:1"** 이 원칙이다. 지금은 한 카테고리에 접두가 최대 8개(Session = `session. tx. vars. run. db. script. license. settings.`) 섞여 있어 키만 보고 위치를 못 찾는다(§3). 해법은 두 갈래: ① **키를 옮기지 않고 카테고리를 쪼갠다**(78 §3의 31 카테고리 안 — Session을 세션/트랜잭션 보호/스크립트·변수로) ② 접두가 카테고리와 정말 다른 소수 키만 **이름을 바꾼다**(§6 표 · `RENAMED` 마이그레이션 부품).
3. **의미 직관 > 위치 연계**가 상충 원칙이다(사용자 "2가지 정보가 상충된다면") — 접두는 **사용자의 일**(`tx.` 트랜잭션 · `vars.` 변수)을 말하고, 위치는 카테고리 표가 따라온다. 반대로 위치를 위해 `session.tx_stale_min`처럼 접두를 늘리지 않는다(길이 ↑ · 뜻 ↓).
4. **길이 규칙**: 접두 ≤ 9자 · 이름 ≤ 2낱말(`_` 하나) · 단위 접미(`_ms` `_secs` `_mb` `_kb` `_pct`)는 값의 뜻이므로 남긴다 · `enabled`/`on`류 마스터는 접두만(`intel.enabled` → 유지 · 새 키는 `probe.enabled`처럼).
5. **동의어·중복**(§5): 뜻이 같은 키가 이름만 다른 경우는 없다(전부 대상이 다르다). 다만 **같은 뜻의 낱말이 두 표기**로 쓰이는 곳이 있다(`dblclick`/`double_click` 없음 · `secs`/`sec` 없음 · `max_*`/`*_max` **양쪽** 25/31 · `conn.`/`connect.` **둘 다** 7/4) — 낱말 표기 규칙을 정해 새 키부터 적용하고 기존 키는 §6 2차에서 정리.
6. **구현(이번 세션)**: `RENAMED` 표 + 읽기 마이그레이션 + `canonical_key`(부품) · 1차 적용 4키(§6-1) · 설정 창 = 그룹 → 카테고리 → **접두 묶음** → 등재 순 정렬(`display_order`) + 키 옆 복사 버튼 + 고급 구분(`ADVANCED`) · 큰 파일 카테고리 신설. ~~**2차(전면 rename · §6-2 표)는 D-146 결정 뒤 T-250**~~ → ✅ 09-29 T-250 적용(§6-2 · 11-01 정합).

## 1. 타 제품 조사(재조사 · 09-28)

| 제품 | 키 체계 | 저장 | 화면과의 연계 | 사용자에게 키가 보이나 |
|---|---|---|---|---|
| **Sublime Text 4** | **1레벨 flat**(`font_size` · `tab_size` · `word_wrap` · `draw_white_space` · 약 200키) · 문법별 오버라이드는 파일 단위(`SQL.sublime-settings`) · 패키지 설정은 패키지별 파일 | JSON(주석 허용) · Default/User 2열 편집 | 설정 "화면"이 없다 — 파일 자체가 UI(왼쪽 기본값 · 오른쪽 사용자) · 키 = 문서 | 늘 보인다(파일이 UI) |
| **VS Code** | **2~3레벨 점 표기**(`editor.fontSize` · `workbench.colorTheme` · `files.autoSave` · `[sql]` 언어 오버라이드 · 1,000+키) | `settings.json`(사용자·작업 영역·폴더 3층) | 설정 UI의 **목차(TOC) = 접두 → 절**의 표(`Commonly Used · Text Editor ▸ Font · Workbench ▸ Appearance …`) — 접두 하나가 여러 절로 흩어질 수 있어 **검색이 주 경로**(id·제목·설명·별칭 `@id:` `@tag:`) · 카드에 키 id 표시 + "Copy Setting ID/JSON" 톱니 메뉴 | 카드에 id · JSON 편집으로도 |
| **IntelliJ IDEA** | 화면 = **트리**(Appearance & Behavior ▸ Editor ▸ …) · 저장 = XML **컴포넌트별 옵션**(`options/editor.xml` `<option name="LINE_SPACING" value="1.2"/>` — 키가 컴포넌트 이름 + 옵션 이름 2레벨) · 고급은 **Advanced Settings**(검색 가능 · id `ide.tooltip.initialDelay`식 점 표기) · Registry는 개발자용 | XML 파일 다수 | 트리 위치와 XML 키는 **무관**(사용자에게 키를 보이지 않음) · Advanced Settings만 id를 보인다 | 거의 안 보인다 |
| **DBeaver** | Eclipse **preference store** 점 표기(`resultset.maxrows` · `sql.editor.autosave.enabled` · `navigator.show.system.objects` · 플러그인별 파일) | `.metadata/.plugins/org.eclipse.core.runtime/.settings/*.prefs` | Preferences **트리**(General · Editors ▸ SQL Editor · Connections ▸ …) · 키는 화면에 없음 · 검색은 페이지 제목만 | 안 보인다(파일에서만) |

관찰:
- **키를 사용자에게 보이는 제품(Sublime · VS Code)은 키 = 문서**이고, 그래서 이름의 뜻이 중요하다. 우리는 VS Code처럼 카드에 키를 보이고 CLI `nsql config`에서 키를 그대로 쓰므로 이쪽이다.
- VS Code도 "접두 = 화면 절"이 **완전히 1:1은 아니다**(`editor.minimap.*`은 Text Editor ▸ Minimap · `workbench.editor.*`는 Workbench ▸ Editor Management) — 대신 **검색 + id 표시 + 복사**로 보완한다. 우리도 같은 보완을 넣었다(검색은 있었고 · 복사 버튼·정렬은 이번).
- Sublime의 flat은 파일 200줄을 통째로 읽는 사용 방식에서만 통한다. 500키 파일을 flat으로 두면 `max_rows`가 그리드인지 로그인지 이름에 넣어야 하고, 결국 `grid_max_rows`처럼 접두가 `_`로 바뀔 뿐이다.

## 2. 현 상태(09-28 · 스크립트 집계)

- 키 498 · 접두 46 · 카테고리 27(트리 8 그룹). (09-28 집계 · 11-01 현재 REGISTRY 약 776키 · 접두 60 · `cat:` 분류 46 · 셈법 = 머리 원천 줄 · 11-01 정합)
- 접두 ↔ 카테고리 **1:1인 접두** 34(`key. intel. grid. explorer. log. window. oracle. project. …`).
- **한 카테고리에 접두가 둘 이상**(위치를 키에서 못 읽는 곳 · 11):

| 카테고리 | 접두 | 비고 |
|---|---|---|
| Session | `session.`(8) `tx.`(14) `vars.`(11) `run.`(8) `db.`(3) `script.` `license.` `settings.` | 가장 심함 — 78 §3-4는 세션 / 트랜잭션 보호 / 스크립트·변수 / 알림(실행 카드)으로 쪼갠다 |
| Performance | `mem.` `perf.` `gfx.` `clipboard.` `editor.undo_*`(5) | 되돌리기 5개는 편집기 ▸ 되돌리기로(78) |
| Connection | `conn.`(7 · 로그인 창 UI) `connect.`(4 · 접속 동작) `probe.`(8) `net.` | **`conn.`/`connect.` 두 표기**(§5) · probe = "서버 상태" 카테고리 후보 |
| Explorer | `explorer.`(23) `meta.`(14) `gen.`(5) | meta = 메타 갱신·캐시(같은 화면의 일이라 접두를 남긴다) |
| Files | `file.`(18) `search.`(7) | ~~파일 검색 카테고리 신설 후보(78)~~ → ✅ 11-21 "외부 변경"(`file.external_*` 8) · "파일 검색"(`search.*` 7) 분류 신설(99c4c4e8 · Editors ▸ 큰 파일 바로 뒤 · 키 이름 그대로) |
| Appearance | `ui.`(33) `toolbar.` `tabs.` | — |
| Log | `log.` `txlog.` `demo.` | `demo.prompted` = HIDDEN |
| Grid | `grid.` `sql.`(1) `export.`(3 · 11-04 D-448) | `sql.copy_keys`류 1개 → `grid.`로 · `export.format`/`name_pattern`/`source` = 결과 내보내기(원칙 3 "의미 직관 > 위치 연계" · 그리드 우클릭에서 쓰는 일이라 Result Sets에 동거) |
| CLI | `cli.` `bulk.` `import.`(6 · 11-04 T-8) | bulk = `nsql import/export` 대량 I/O — CLI 카테고리에 두되 접두 유지 · `import.` = 가져오기 표본·미리보기·인코딩·실패 처리(GUI Import 창과 CLI 공용 · bulk 옆) |
| Window | `window.` `statusbar.` | — |
| Editor | `editor.` `layout.`(1) | `layout.editor_split_pct` = HIDDEN |

- **접두가 카테고리와 어긋난 키**(접두는 A인데 다른 카테고리에 있는 것): `ui.ime_hint`(Appearance) → 09-28 `input.ime_hint`로 · `editor.undo_*` 5(Performance) · `editor.tab_line_scratch`(뜻이 바뀌어 `_unsaved`) · `license.gates_dev`(Session · 뜻 바뀜 `license.gates`).

## 3. 왜 못 찾나(원인 셋)

1. **접두가 "일"을 가리키고 카테고리는 "화면"을 가리킨다** — `tx.stale_min`은 트랜잭션의 일이지만 화면에는 "세션" 카테고리에 있다. 사용자는 키를 보고 "트랜잭션" 카테고리를 찾는데 없다.
2. **카테고리 안 순서가 등재 순**이라 같은 접두가 흩어진다(Session 안에 `session.*`이 세 군데) — 이번에 `display_order`로 접두 묶음 정렬(§6-3).
3. 카드에 키는 있지만 **가져갈 길**(복사)이 없었고, 트리 경로(그룹 › 카테고리)는 검색 결과에서만 보였다.

## 4. 1레벨 vs 멀티레벨 — 추천

| 기준 | 1레벨(Sublime) | **2레벨(권장)** | 3레벨+(VS Code 일부) |
|---|---|---|---|
| 뜻 | `max_rows`만으로는 대상 불명 → `grid_max_rows`로 길어짐 | `grid.max_rows` — 대상 + 값 | `grid.fetch.max_rows` — 절까지 |
| 위치 연계 | 없음(파일 = UI) | **접두 = 카테고리**로 가능(1:1 유지 시) | 절까지 연계되나 절 이동 때마다 키가 깨짐 |
| 길이 | 같은 뜻이면 오히려 김(`_` 접두) | 짧다 | 길다 |
| CLI/검색 | `config set max_rows` 충돌 | `config list grid` 접두 필터가 곧 화면 | 세 토막 타이핑 |
| 마이그레이션 | 전면 | 소수 | 절 재편마다 |

**추천 = 2레벨 고정** + 다음 셋:
- **접두 = 설정 창 카테고리 1:1**을 목표로 카테고리를 쪼갠다(78 §3 안 채택 · 키는 그대로).
- 접두를 못 맞추는 소수(§2 "어긋난 키")만 이름을 바꾼다 — `RENAMED` 표로 옛 파일·CLI 호환.
- 카드에 **경로(그룹 › 카테고리)** 를 검색 결과뿐 아니라 늘 보이고(78 §7 절 머리글과 같이 T-186에서), 키 옆 **복사 버튼**(09-28 구현).

## 5. 동의어·중복 검토(09-28)

"같은 뜻, 다른 이름" 쌍은 **없다** — 비슷해 보이는 것은 전부 대상이 다르다. 대신 **낱말 표기가 둘인 곳**이 있다:

| 항목 | 사례 | 판정 · 규칙 |
|---|---|---|
| `max_*` vs `*_max` | `grid.max_rows` `log.max_lines` `search.max_file_kb`(25) ↔ `explorer.index_max` `intel.max_items`·`run.toast_max`·`editor.undo_max`(31) | 둘 다 쓰인다. **규칙(새 키)**: 상한은 `max_<대상>`(`max_rows`) · 대상이 접두에 이미 있으면 `_max`(`explorer.index_max`) — 즉 **뒤에 오는 낱말이 대상**일 때만 `max_` 접두 |
| `conn.` vs `connect.` | `conn.*` 7 = 로그인 창 UI(폭·확인 시간) · `connect.*` 4 = 접속 동작(동시 수·재접속) | 대상이 다르다(창 vs 동작) → `conn.` → **`login.`** 으로 바꾸면 뜻이 선다(§6-2 후보) |
| `secs`/`ms`/`min` | `tx.stale_min` `session.idle_secs` `ui.fade_fast`(ms 접미 없음) `ui.copy_feedback_ms` | 단위 접미는 **늘 붙인다** — `ui.fade_fast/slow`·`ui.slide_ms`처럼 빠진 3개는 §6-2 |
| 색 | `*_color` 통일(`editor.tab_accent`만 예외) | `editor.tab_accent` → `editor.tab_accent_color` 후보 |
| 켜기/끄기 | `*.enabled` · `*.visible` · 접두만(`editor.minimap`) | 셋 다 뜻이 다르다(기능 켬 / 보임 / 표시 요소) → 유지 |
| 글꼴 | `ui.font_face`·`editor.font_face`·`grid.font_face`·`explorer.font_size` | 대상별 · 중복 아님 |
| 상한 KB | `search.max_file_kb` `ext.rainbow_pairs.max_kb` `intel.max_doc_kb` `file.external_merge_max_kb` `log.file_max_kb` | 대상별 · [72](72-size-limits-and-large-file-constraints.md) 원장 |
| 스레드 | `search.threads` `project.scan_threads` | 대상별 |
| 더블클릭 | `ui.dblclick_ms` 하나 | — |
| IME | `ui.ime_hint` ↔ `ui.ime_hint_watch`(부모·자식) | 09-28 `input.`으로 · 종속 등재 |

## 6. 이행

### 6-1. 1차(이번 세션 · 구현)
- 부품: `nsql_settings::RENAMED`(옛→새) · `Settings::migrate_renamed`(읽기 때 옮김 · 새 키가 있으면 옛 값 버림 · 옛 줄은 다음 저장 때 사라짐) · `canonical_key`.
- 적용: `ui.ime_hint`→`input.ime_hint` · `ui.ime_hint_watch`→`input.ime_hint_watch`(둘 다 Input 카테고리 · 종속) · `editor.tab_line_scratch`→`editor.tab_line_unsaved`(뜻이 "미저장 탭"으로) · `license.gates_dev`→`license.gates`(D-145).
- 설정 창: `display_order` 정렬 · 키 복사 버튼 · `ADVANCED`/`is_advanced` · 큰 파일 카테고리(`CatLargeFiles`).

- **10-20 3차(D-313)**: Ctrl 관련 7쌍 = `objlink.click`→`ctrl.click` · `editor.desc_inline_ctrl`→`ctrl.desc_inline` · `editor.inline_ctrl_scope`→`ctrl.desc_scope` · `editor.inline_ctrl_full_kb`→`ctrl.full_kb` · `editor.inline_ctrl_off_kb`→`ctrl.off_kb` · `bookmark.inline_label_ctrl`→`ctrl.bookmark_label` · `bookmark.inline_label_ctrl_scope`→`ctrl.bookmark_scope` · 새 분류 Ctrl Key(접두 `ctrl.` ↔ 분류 1:1 · §2 원칙).

- **10-24(138차)** 새 키 = `vars.refresh_on_run`(Script ▸ Variables · Bool · 기본 on · D-355) · `ui.theme_watch`(Appearance · ADVANCED · Linux 테마 감시) · `odbc.cancel`(HIDDEN · DBMS ▸ 드라이버 · auto|on|off · T-414) · `driver.info_clickhouse`(DBMS ▸ 드라이버 정보 행 · T-415) · `driver.info_db2` · `driver.info_access`(10-25 · DBMS ▸ 드라이버 정보 행 · 안내문 · `config list` 제외 = info 키 규칙) · **구현(T-422 · D-357 · 855b9ad6)** = `outline.show_select` · `outline.show_dml` · `outline.show_ddl` · `outline.show_other`(off · 초안 `show_commands`에서 바뀜) · `outline.show_declared`(on) · `outline.expand_depth`(1 · Int 0~8) · `outline.follow_caret`(on) — 분류 Editors ▸ Outline · **`outline.sort`(position|name|kind · 기본 position · 10-25 c9134a63 구현)** · **`outline.grid_columns`(Bool · 기본 on · Editors ▸ Outline · 마지막 포커스가 그리드면 컬럼 목록 · T-423 ② 4d160da9)**.

- **10-26(139차 win)** 새 키 = `ui.icon_prewarm`(Appearance · Bool · 기본 on · HIDDEN · T-430 · 아이콘 마스크 선굽기 스레드 `nsql-icons` 스위치 · 39 §3-3).

### 6-2. 2차 후보(D-146 결정 뒤 · T-250) — ✅ 09-29 적용(아래 표 그대로 · `RENAMED` 11쌍 · 새 분류 Server status / Transaction safety / Script & variables / Run cards / Undo · 옛 키는 읽기 마이그레이션·CLI `config`에서 그대로 통함)
| 옛 | 새 | 이유 |
|---|---|---|
| `conn.*`(7) | `login.*` | 로그인 창 UI임을 이름이 말하게 · `connect.`와 표기 충돌 해소 |
| `editor.undo_*`(5 · Performance) | 그대로 · 카테고리만 편집기 ▸ 되돌리기(78) | 접두는 맞다 |
| `sql.copy_keys`류 `sql.`(1) | `grid.` | Grid 카테고리 |
| `ui.fade_fast` `ui.fade_slow` `ui.slide_ms`(있음) | `ui.fade_fast_ms` `ui.fade_slow_ms` | 단위 접미 |
| `editor.tab_accent` | `editor.tab_accent_color` | 색 접미 |
| `tx.*` `vars.*` `run.toast*` | 그대로 · 카테고리 쪼갬(78 §3-4) | 접두 = 일 |
| `demo.prompted` `settings.*` `layout.*` | HIDDEN 유지 | 화면에 없음 |

### 6-4. 확장 설정 키 규칙(09-30 · 사용자 "확장은 `ext.` 구분을 앞에")

- **확장이 소유한 설정 키 = `ext.<확장>.<키>`** — `<확장>` = 확장을 식별하는 짧은 이름(snake_case · 예 `sqlfmt_kiros33` · `rainbow_pairs` · `hello`) · 매니페스트 `settings_prefix` = `ext.<확장>.` · 호스트는 접두로 그 확장의 설정만 넘긴다.
- 3차 이름 바꿈(`RENAMED` 13쌍 · 옛 줄은 읽기 이주 · CLI `config`는 옛 키도 통함): `sqlfmt.*` → `ext.sqlfmt_kiros33.*` · `rainbowpair.*` → `ext.rainbow_pairs.*` · 샘플 `hello.say` → `ext.hello.say`.
- 새 확장은 처음부터 이 규칙으로(30 §2 확장점 규칙 · 68 SDK 문서).
- ★ **동적 등록(10-27 · 146차 · T-258)** — 확장이 모듈 메타 `settings`(SDK `SettingDef` · 키 = `ext.<확장>.<키>`)로 선언하면 런타임 레지스트리 층에 들어가 설정 창 분류(확장 이름)·`Settings::get`·게스트 설정 JSON에 나온다 · **앱 `REGISTRY`에 정적으로 더하지 않는다**(기존 `ext.sqlfmt_kiros33.*` · `ext.rainbow_pairs.*`는 정적 유지) · 한계 = CLI `nsql config`는 동적 키를 모른다(`UnknownKey`) · 종속 잠금(§8)은 정적 `DEPENDS`만.
- ★ **확장 명령 단축키(10-28 · 149차 · D-370)** — 확장이 메타 `commands[].key`로 기본 키를 내면 호스트가 **`key.<명령 id>` 설정을 그 확장 분류에 동적 등재**한다(라벨 "Shortcut: <명령>" · Text · 기본 "" = 확장 기본 키 · `none` = 없음) → 사용자 지정이 키맵·메뉴 표시에 그대로 반영(`Keymap::from_settings` · `sync_menu_shortcuts`가 동적 명령도 돈다). 앱 정적 명령의 `key.*`(정적 레지스트리)와 같은 이름 규칙.
- ★ **RENAMED의 새 키가 동적 키일 때(10-28)** — 기동 때 새 키가 아직 미등록이면 옛 값을 **새 이름으로 unknown에 보관**(종전 = 폐기) → 확장 등재 직후 `adopt_unknown`이 값으로 올린다. 예 = `editor.seq_default` → `ext.insert_sequence.default`.

### 6-5. ★ 시간 단위 규칙 + 단위 변환 이주(09-30 · 사용자 "10초를 초과하면 초 OK · 그 이하면 ms · 기존 설정 마이그레이션")

- 규칙: **기본값이 10초 이하인 시간 설정 = ms(`_ms`)** · 10초 초과 = 초(`_secs`) · 분(`_min`) 그대로 · `0 = 끔`인 타임아웃류(`session.call_timeout_secs` · `tx.*_timeout_secs` · `db.statement_timeout` · `db.cursor_idle_secs`)는 보통 값이 수십 초 이상이라 초 유지.
- 부품 **`nsql_settings::RESCALED`** `(옛 키, 새 키, 배수)` — `migrate_renamed`가 옛 줄을 새 키로 **곱해서** 옮긴다(옛 기본값 × 배수 = 새 기본값이라 줄이 남지 않음 · 새 키가 이미 있으면 옛 값 버림 · 소수 옛 값 허용) · `canonical_key`/`alias_scale` · `Settings::set(옛키)` = 옛 단위 해석(×배수) · `Settings::get_as(옛키)` = 옛 단위로 되돌려 답(CLI `config get`) · `get` = 늘 새 단위.
- 적용(6 + 접미 1): `meta.refresh_idle_secs`→`meta.refresh_idle_ms` · `probe.timeout`→`probe.timeout_ms`(하한 100) · `probe.retry_delay`→`probe.retry_delay_ms`(하한 5000 = 26 §8) · `ui.toast_secs`→`ui.toast_ms` · `run.toast_hide_secs`→`run.toast_hide_ms` · `project.autosave_change_secs`→`project.autosave_change_ms` · `explorer.typeahead_timeout`→`explorer.typeahead_timeout_ms`(값 그대로 · RENAMED).
- 새 시간 키는 처음부터 이 규칙으로 · 단위를 바꾸면 RESCALED 한 줄 + 라벨 `(ms)` + 사용처 `from_millis` + 문서 키 이름 + 시험 `rescaled_keys_migrate_with_unit`(배수 검산).

### 6-6. 분류 "결과 필터" · "고속 스크롤"(10-06 · 사용자 요구)

- **데이터 편집기 ▸ 결과 필터**(새 분류 · 종전 결과 셋 분류에서 분리): `grid.filter_enabled`(사용 여부 · 새 키) · `grid.filter_funnel`(always/hover/none · 종전 on/off → 선택) · `grid.filter_strip` · `grid.filter_pick_max` · `grid.filter_values_max` · `grid.filter_popup_rows`(새 키 · 12) · `grid.filter_values_scope`(others/all · 새 키) · `grid.filter_list_max` · `grid.condition_bar`(인라인 조건 입력란 · 기본 on · 새 키 · 10-06 4차).
- **사용자 인터페이스 ▸ 고속 스크롤**(새 분류 · 종전 입력 분류에서 분리): `scroll.*` 8키(`scroll.fast` · `fast_speed` · `fast_grid_extra` …).
- 키 이름은 그대로(접두 = 일 · 분류만 나눔 · `RENAMED` 없음). 검색 `filter` · `scroll`로 두 분류가 바로 나온다(journal 10-06 §9 ②).

### 6-7. 편집기 줄 간격 2키(10-21 · 134차 win · [118](118-editor-line-spacing.md) · ✅ D-315(10-22 확정) · 11-01 정합)

- **편집기 ▸ Editor**(분류 `CatEditor` · `editor.font_size` 다음): `editor.line_height_mode`(Choice multiple \| exact \| at_least · 기본 multiple) · `editor.line_height`(Text · 기본 `1.2` · 방식에 따라 배수 또는 px).
- 방식과 값을 두 키로 나눈 이유 = VS Code `editor.lineHeight`처럼 값 크기(< 8 = 배수)로 뜻을 가르면 뜻이 숨는다 · 새 키라 `RENAMED` 없음.


### 6-8. 확장 드라이버 다운로드 키(10-22 · 136차 · T-29 · D-348 · 10-23 = 분류 DBMS ▸ 드라이버)

> ★ **10-23(542250c) = 새 분류 DBMS ▸ 드라이버**(`CatDbmsDrivers` · DBMS 그룹 맨 앞 · 고급 토글 대상)로 모음 = `driver.auto_install`(접속 → 이동) · `driver.repo` · `driver.http_timeout_secs`(CatInternal HIDDEN → **노출**) + 읽기 전용 info 3(`driver.info_folder` · `driver.info_index` · `driver.info_installed`(+ [드라이버 관리자…] 버튼)) · DBMS별 드라이버 행 `mysql.info_driver` 신설(pg/mssql/sqlite/oracle info 키와 같은 꼴 · 내장/확장 설치됨/미설치 3상태). 아래 줄의 분류 표기(CatInternal · 접속)는 그 전 기록.

- 분류 = **CatInternal**(설정 창에 안 보임 · HIDDEN) · `driver.repo`(Text · 기본 **`SosomLab/nexa-sql`**(D-349 · 10-22 · 별도 드라이버 저장소 없음) · 색인 `drivers/index.json`(drivers.yml 봇이 갱신)·자산(Releases 태그 **`drivers-v<ver>`** · pre-release · `nsql-driver-<id>-<ver>-<os>-<arch>.zip`/`.sig`/`.sha256` · 10-29 T-454 정정 · 종전 표기 "`driver-*`")을 받을 GitHub 저장소) · `driver.http_timeout_secs`(Int 5~600 · 기본 30 · 10 s 초과라 `_secs` · §6-5).
- 토큰은 설정 키로 두지 않는다 = 환경 변수 `NSQL_GITHUB_TOKEN`만(설정 파일에 비밀을 남기지 않음) · 자동 갱신 확인 키 `driver.check_updates`는 GUI 배지와 함께 2차.
- ★ **`driver.auto_install`**(10-23 · D-350 C단계) = Bool · 기본 **on** · 분류 ~~**접속**(`CatConnection`)~~ → **DBMS ▸ 드라이버**(`CatDbmsDrivers` · 10-23 이동 · 위 머리 줄 · 11-01 정합) · 설정 창에 보임 · 라벨 "없는 드라이버 자동 설치" · 끄면 접속 시 -1350 + 설치 안내만.
- ★ **`driver.net_check_ms`**(11-10 · D-473) = Int 0..10000 · 기본 **1500** · 분류 **DBMS ▸ 드라이버**(`CatDbmsDrivers`) · 단위 ms(§6-5 · 기본 10초 이하) · 드라이버 다운로드 직전 도달 게이트 예산 · 0 = 끔 · [22 §3-0-1](22-driver-extensions.md).
- ★ **`editor.find_keep_last_match`**(11-10 · D-474) = Bool · 기본 **off** · 분류 **편집기**(`CatEditor`) · 찾기 입력 중 결과가 없을 때 직전 일치 선택을 유지(on = 종전) · 끄면 선택을 시작점으로 접음 · 라벨·설명 `LblFindKeepLastMatch`/`DescFindKeepLastMatch` · [journal 11-10 §8](journal/2026-11-10.md).
- ★ **`editor.word_wrap`**(11-10 · 사용자) = Bool · 기본 **off** · 분류 **편집기**(`CatEditor`) · 편집기 자동 줄 바꿈(모든 탭 · 큰 파일 탭은 `enforce_large`가 강제로 끔) · 보기 메뉴 "자동 줄 바꿈"(✓) · 팔레트 "보기: 자동 줄 바꿈 켜기/끄기"(`PalKind::Switch`) · 키맵 명령 `view.word_wrap`(기본 키 없음) · [journal 11-10 §10](journal/2026-11-10.md).
- ★ **`vars.secret_names`**(11-11 · D-480) = Text · 기본 **`PASS,PWD,SECRET,TOKEN`** · 분류 변수 · 비밀로 가릴 치환 변수 이름 키워드(쉼표 구분 · 대소문자 무시 · 이름에 들어 있으면 가림 · 빈 값 = 이름 규칙 없음 · `ACCEPT … HIDE`는 무관) · GUI 기동·변경 · CLI 첫 읽기 때 적용 · [journal 11-10 §12](journal/2026-11-10.md).
- ★ **`vars.reveal_secret`**(11-11 · D-480) = Bool · 기본 **on** · 분류 변수 · 변수 창 비밀 행 값 열 오른쪽 끝 👁 = 누르고 있는 동안만 원문(끄면 버튼 없음) · [journal 11-10 §12](journal/2026-11-10.md).
- ★ **`driver.auto_upgrade`**(10-30 밤 · 185차 · D-423) = Bool · 기본 **on** · 분류 **DBMS ▸ 드라이버**(`CatDbmsDrivers`) · 라벨/설명 i18n · 켜면 그 드라이버로 접속할 때 캐시된 색인이 새 판을 말하면 설치 후 새 판으로 접속(열린 세션은 옛 판 · 실패 = 설치판으로 접속) · GUI·CLI 기동 때 `set_auto_upgrade`로 반영 · [22 §3-0b](22-driver-extensions.md).
- ★ **`driver.check_updates`**(10-23 · fbe5001) = Bool · 기본 **on** · 분류 **DBMS ▸ 드라이버** · 라벨 "드라이버 갱신 하루 1회 확인" · 색인 캐시 24시간 초과일 때만 GET 1 · 새 버전 = 상태줄 안내 + 로그(자동 교체 없음) · ★ **10-27 설명 갱신(D-364)** = 영어 "Once a day at startup, re-read the driver index; when installed drivers have newer versions, show a notice with an [Update] button (status bar and log too). Nothing is replaced until you click it" · 한국어 "하루 1회 기동 때 드라이버 색인을 다시 읽어 설치된 드라이버에 새 버전이 있으면 [갱신] 버튼이 있는 안내를 띄웁니다(상태줄·로그에도). 누르기 전에는 바꾸지 않습니다"(`Msg::DescDriverCheckUpdates`).

### 6-9. SSH 터널 키(10-28 · 159차 · T-3 · D-388)

- `ssh.command` = Text · 기본 `ssh` · 분류 **접속**(`CatConnection`) · **고급**(ADVANCED) · 빈 값 = 터널 비활성("SSH: tunnels are disabled …") · 경로를 넣으면 그 실행 파일.
- `login.window_h` 기본값 614 → **648**(10-28 · 160차 · 접속 창 SSH 줄 · D-389 · 저장한 값은 유지).
- `ssh.connect_timeout_secs` = Int 1..=120 · 기본 15 · 분류 접속 · 라벨 "SSH 터널 대기 상한(초)" · 포워딩 포트가 열릴 때까지 + ssh `ConnectTimeout` · 10초 초과라 `_secs`(§6-5).

### 6-10. 텍스트 셰이핑 스위치(10-29 · 166차 · T-11 · D-383)

- `ui.text_shaping` = Bool · 기본 **off** · 분류 **모양**(`CatAppearance`) · 라벨 `LblTextShaping` · UI 텍스트(라벨·메뉴·대화상자 · 비례 글꼴)만 rustybuzz 배치로 그린다(편집기·그리드 고정폭 제외) · 켜면 OS 래스터(GDI/CoreText) 대신 글리프 래스터 · 스파이크 A/B 측정용 · 변경 즉시 반영.

### 6-11. OFFSET 재질의 겹침 검사(10-29 · 171차 · T-116)

- `grid.overlap_check` = Bool · 기본 **켬** · 분류 = 결과 그리드 · OFFSET 재질의로 다음 페이지를 받을 때 직전 페이지 꼬리 1행을 겹쳐 받아 대조(다르면 오류 · 같으면 꼬리 떼고 이어 붙임) · 끄면 종전 동작 · 페이지당 한 행 추가 전송([43 §9-3](43-fetch-model-and-result-tabs.md)).

### 6-12. CLI 셸 기록(10-29 · 175차 · T-453)

- `cli.history_max` = Int 0~100000 · 기본 **500** · 분류 CLI(`CatCli`) · `nsql shell` 대화형(터미널)일 때 ↑/↓ 기록에 남기는 줄 수 · 파일 = 설정 폴더 `shell_history` · **0 = 기록 안 함** · 파이프·배치(비TTY)는 늘 기록 안 함.

### 6-13. 서버 호출 상한 라벨(10-29 · 176차 · T-128)

- `session.call_timeout_secs` 라벨 "Oracle 호출 상한(초)" → **"서버 호출 상한(초)"**(`LblCallTimeout`) · 설명 = Oracle·SQL Server 공용(Oracle = 넘겨도 세션 유지 · SQL Server = 소켓 닫고 다음 실행에 재접속) · 키·단위·기본(0 = 끔) 그대로.

### 6-14. 자동 커밋 · 자동완성 설정의 CLI 범위(10-29 · 178차 · T-453)

- `session.autocommit`(기본 on) = GUI + **`nsql shell`** · `nsql run`·export·import 등 = 이 설정과 무관하게 수동 + 끝날 때 커밋(SQL*Plus 관례 · 스크립트 호환 · 사용자 결정 ⑤b) · 설명(`DescAutocommit`)에 CLI 범위 명시 · 셸·스크립트 `SET AUTOCOMMIT`이 우선.
- `intel.insert_alias` · `intel.alias_style` · `intel.alias_upper` · `intel.insert_case` = GUI 코드 완성 + **CLI 셸 Tab**(`CompleteCfg::from_settings` · 셸 기동 때 읽음) · `intel.insert_alias` 기본 off 그대로(사용자 10-30 "현행 유지").

### 6-15. 문자열 안 `&` 치환(10-30 · 179차 · T-149 · D-141)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `script.define_in_strings` | Bool | **on** | 스크립트·변수(`CatScriptVars`) | on = SQL*Plus 그대로(`'…'` 안 `&이름`도 치환) · off = 문자열 리터럴 안은 글자 그대로·묻지 않음(`'R&D'` 보존) · 주석 안은 늘 치환 없음 · GUI·CLI(러너 5곳) 공용 |

- 상태줄 `&` 세그먼트(블록 `define` · `statusbar.layout`)의 auto/on/off는 이 키가 아니라 `script.define`을 바꾼다(모든 세션에 즉시).

### 6-16. 들여쓰기 감지(10-30 · 180차 · T-69)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.detect_indent` | Bool | **on** | 편집기 | 파일을 열 때 앞 2000줄에서 탭/공백·폭을 감지해 **그 탭에만** 적용(전역·확장자 설정 불변) · 끄면 종전 계층 그대로 · 상태줄 팝업 "버퍼에서 감지"는 이 키와 무관하게 언제든 |

### 6-17. 미니맵 자동 숨김(10-30 · 180차 · T-110 2-5)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.minimap_min_cols` | Int(0~300) | **60** | 편집기 ▸ 미니맵 | 본문 폭이 이 열 수보다 좁으면 미니맵을 그리지 않음(`editor.minimap` 켬 설정은 유지 · 넓히면 복귀) · 0 = 늘 표시 · 변경 즉시 반영 |

### 6-18. 미니맵 저장 뒤 수정 줄(10-30 · 180차 5차 · T-110 2-4)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.minimap_dirty` | Bool | **off** | 편집기 ▸ 미니맵 | 저장본 대비 추가·수정·삭제 줄을 미니맵 왼쪽 가장자리에 표시(거터 표시 `editor.diff_marks`와 별개) · 변경 즉시 반영 · 기준 = 열 때·저장 때의 본문 |

### 6-19. 미니맵 git 변경 줄(10-30 · 181차 8차 · T-110 2-3)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.minimap_git` | Bool | **on** | 편집기 ▸ 미니맵 | git 저장소 안 파일이면 HEAD 대비 추가·수정·삭제 줄을 미니맵 왼쪽 **안쪽 열**에 표시(바깥 열 = `editor.minimap_dirty`) · 끄면 기준선 비움 · 변경 즉시 · **`statusbar.git`이 꺼져 있으면 HEAD를 읽지 않으므로 표시 없음** · 갱신 주기 = `statusbar.git_secs` |

### 6-20. 오프라인 메타 상한(10-30 · 182차 9차 · T-121 ②)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `meta.cache_mb` | Int(0~4096) | **256** | 성능 | 세션이 모두 끊긴(오프라인) 서버 탐색기들이 들고 있는 메타의 합계 상한(MB) · 넘으면 오래 안 쓴 서버부터 컬럼 층 → 전체 순으로 비움 · 0 = 상한 없음 · 점검 주기 = 세션 유휴 틱(`session.idle_secs` = 0이면 점검 안 함) |

### 6-21. 프로젝트에서 덮어쓸 수 있는 키(10-31 · 186차 · T-39b · [67 §8](67-project-workspace.md))

- 프로젝트 파일 헤더 `settings` 절에 둘 수 있는 키 = `nsql_settings::project_allowed(key)`가 참인 것만 — `editor.*`(글꼴·미니맵 폭 제외) · `format.*` · `script.define*` · `grid.null_text` · `intel.insert_*`. 그 밖(드라이버·SSH·확장·라이선스·성능·창·세션·네트워크·비밀)은 무시 + 로그(받은 프로젝트를 여는 것만으로 위험한 동작이 켜지지 않게).
- 적용 = 실행 중 overlay(`project` 층 · settings.conf에 쓰지 않음 · 프로젝트를 닫으면 원복) · 새 키를 추가할 때 이 함수의 허용 여부를 함께 정한다.

### 6-22. 툴바 그룹 안 순서 · 그룹 표시(10-31 · 188차 · T-278)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `toolbar.items` | Text | ""(= 정의 순 · 전부 표시) | 모양 | 그룹 안 버튼 순서 + 그룹 표시(order 문법) · 그룹 순서 = `toolbar.layout` · 버튼 표시 = `toolbar.hidden`(종전 그대로) · 편집 = 툴바 우클릭 ▸ 툴바 설정(편집 창 · 그룹 행 잠금 해제 · 자식 ▲▼) · 변경 즉시 · 초기화에 포함 |

### 6-23. 설정 창 프로젝트 스위치 기억(10-31 · 192차 18차 · D-428)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `ui.prefs_project` | Bool | off | 모양 · HIDDEN | 설정 창 하단 "프로젝트" 스위치의 마지막 상태(라벨 "설정 창: 프로젝트 범위") · 토글 = 저장(`ui.prefs_advanced`와 같은 길) · 창을 열 때 복원 · 프로젝트가 없으면 늘 꺼짐(값은 그대로) · 바꿔도 재시작 안내 없음 |


### 6-24. SQL 포맷 강 정렬 · PL/SQL 블록(10-31 · 192차 19·20차 · T-255 · D-416 · [95 §10·§11](95-sql-formatter.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `format.indent_style` | Choice | `standard` | 포맷 | `standard`(지금 모양) · `river`(절·JOIN·ON·AND/OR 머리를 강 열에 오른쪽 맞춤 · 공백만) · CLI `nsql format`·GUI 같은 값(pair `indent_style`) |
| `format.plsql` | Choice | `off` | 포맷 | `off`(PL/SQL 블록 원문 통과) · `indent`(줄바꿈 유지 · 줄 앞 들여쓰기만 구조 깊이로 · 판정 실패 = 원문) · `full`(v2 · 지금은 `indent`와 같음) · ★ 29차 `full` 구현 = 블록 안 단위 SQL을 SQL 포매터로 펼쳐 그 깊이에(`CURSOR … IS`/`OPEN … FOR` 뒤 = 한 단 더 · 짧은 DML = 한 줄 유지) · ★ 32차 v2 = T-SQL·PL/pgSQL 표 · 원천 방언은 **설정 키가 아니라 pair `dialect`**(GUI = 세션 방언 · CLI `-d`) · [95 §11-4](95-sql-formatter.md) |

- 재발 방지 = nexa-sql 시험 `registry_format_keys_are_all_option_keys`(레지스트리 `format.*` − {`default`, `max_kb`} ⊆ `nsql_format::OPTION_KEYS`) — 19차에 `indent_style`이 OPTION_KEYS에 없어 CLI·GUI가 값을 넘기지 못한 결함의 재발 방지.

### 6-25. 파일 모드 hot exit(10-31 · 192차 21차 · T-165 P3 ② · D-181 · [70](70-autosave-and-restore.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `project.hot_exit` | Choice | `always` | 프로젝트 | `always` = 프로젝트 없이 쓸 때도 종료 때 미저장 탭(상한 `project.unsaved_max_mb` 이하)을 묻지 않고 `<설정 폴더>/workspaces/hot-exit.nsql-project`에 보관 → 다음 기동에 복원(한 번 · 복원 뒤 문서 삭제) · `off` = 종료 때 탭별 저장/버림/취소 묻기(남은 문서 삭제) · 상한을 넘는 탭은 always여도 묻는다 · 프로젝트 모드는 프로젝트 파일이 담당(이 문서 안 만듦) |
| `project.gitignore` | Bool | `on` | 프로젝트 | Goto Anything(Ctrl+P) 색인이 각 프로젝트 루트의 **최상위 `.gitignore` 하나**를 간이 해석해 무시 파일을 뺀다(깊은 .gitignore는 보지 않음) · 끔 = 종전 · 바꾸면 색인 캐시 무효화(`project.exclude`와 같은 자리) · 파일 검색은 `search.gitignore` 따로 · 기본 on = D-440(사용자 결정 표시 · 216차 · T-290) |

### 6-26. 미니맵 배율 · 위치(10-31 · 192차 23차 · T-110 3-2·3-3 · [46](46-minimap-features.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.minimap_scale` | Choice | `2` | 편집기 | 미니맵 줄당 높이(px) `1`/`2`/`3` · `auto` = 문서 전체가 띠에 들어가는 가장 큰 배율(없으면 1) · 즉시 반영(전 탭) |
| `editor.minimap_side` | Choice | `right` | 편집기 | 미니맵 위치 · `left` = 거터 바로 오른쪽(본문이 띠 뒤로) · 즉시 반영 |
| `editor.minimap_autohide` | Bool | off | 편집기 | 켬 = 편집기 위 마우스 이동·휠 뒤 1.2초 동안만 미니맵 내용을 그림(자리는 비워 둔 채 · 본문 폭 그대로) · 25차 추가 · 즉시 반영 |

### 6-27. 북마크 이동 제안 · 저장 시 복사본(10-31 · 192차 27차 · T-167 B5·B6 · [69 §9](69-bookmarks.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `bookmark.move_suggest` | Bool | on | 북마크 | 내용 해시가 같은 파일을 열면 "이 내용에 붙어 있던 북마크 N개 · 이어 붙일까요" 띠(D-163) · 끄면 띠 없음 |
| `bookmark.save_copy_on_save` | Bool | on | 북마크 | 객체 DDL 탭을 파일로 저장할 때 그 북마크의 복사본을 새 파일에 만든다(D-167 · 원본 유지 · 출처 칩) · 끄면 복사 안 함 |

### 6-28. 백업 쓰기 묶음(10-31 · 192차 28차 · T-165 P3 ① · [70 §3](70-autosave-and-restore.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `project.backup_batch` | Int | 8 | 프로젝트 · HIDDEN | 자동 저장 틱 한 번에 백업 스레드로 넘기는 미저장 파일 탭 스냅숏 최대 개수(만료분만 · 나머지는 다음 틱) |

### 6-29. 미니맵 섹션 헤더 · 북마크 B4d(10-31 · 192차 31차 · T-110 3-4 · T-167 B4d · [46](46-minimap-features.md) · [69 §9-5](69-bookmarks.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.minimap_sections` | Bool | off | 편집기 | 구분선 주석·`#region` 이름을 미니맵 띠에 작은 글자로(활성 탭 · 큰 파일 L1+ 제외) |
| `bookmark.undo_secs` | Int 0~60 | 5 | 북마크 | 제거 뒤 [되돌리기] 토스트 수명(초) · 0 = 토스트 없음 |
| `bookmark.confirm_clear` | Bool | on | 북마크 | 문서 전체 지우기 = 5초 안 두 번 실행해야 지움 · 끄면 바로 지움 |
| `bookmark.max_groups` | Int 0~500 | 50 | 북마크 · HIDDEN | 그룹 수 상한(넘으면 새 그룹 거부 + 상태줄 안내 · 39 부하원 상한) |

### 6-30. 포맷 프리셋(10-31 · 192차 35차 · D-431 · [95 §12](95-sql-formatter.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `format.preset` | Choice default\|kiros33\|river\|custom | default | SQL 포맷(맨 위) | 고르면 내장 프리셋의 스타일 키 값을 복사해 적용(5초 되돌리기) · 스타일 키가 바뀌면 일치 이름/`custom`으로 동기 · 프로젝트 범위 제외 |

### 6-31. T-SQL IF 본문(11-01 · 212차 · D-433 · [95 §11-4](95-sql-formatter.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `format.tsql_if_body` | Choice next\|block | next | SQL 포맷(`format.plsql` 바로 아래) | T-SQL `BEGIN` 없는 IF 본문 범위 — `next` = 다음 한 문장 전체(의미 보존) · `block` = 원문에서 더 깊게 들여쓴 줄 전부 · 스타일 키(바꾸면 `format.preset` = custom 동기) |

### 6-32. 구문 색 프리셋 · 선택 불투명도(11-05 · T-78 · D-380 · [35](35-editor-colors-reference.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.color_preset` | Choice nexa\|dbeaver\|golden | nexa | Editor | 구문 색 프리셋(DBeaver · Golden = 35 §1·§2 실측값 · 선택·배경은 바꾸지 않음) |
| `editor.selection_opacity` | Int 10~100(%) | 100 | Editor | 선택 블록 불투명도(100 = 종전 불투명 · 낮추면 구문 색이 비치는 워시) |

명명 확인 = 둘 다 Editor 분류의 `editor.` 접두 · 비율 값은 `_opacity`(퍼센트 정수 · 시간 단위 규칙 6-5와 무관).

### 6-33. 11-06 새 키 5(C-1 · D-463 · D-464 · [journal 11-06 §3·§5](journal/2026-11-06.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.git_gutter` | Bool | on | Editor | git 추적 파일의 HEAD 대비 변경 줄을 거터 둘째 띠로(C-1 · 끄면 띠·폭 원복) |
| `editor.git_popup` | Bool | on | Editor | 거터 git 띠 클릭 = 덩어리 diff 팝업(편집기 ↔ HEAD · C-1 · D-477 · 11-10) |
| `editor.git_context` | Int | 3 | Editor | git 덩어리 팝업의 위아래 문맥 줄 수(C-1 · D-477 · 11-10) |
| `history.enabled` · `history.max_per_item` · `history.max_mb` | Bool · Int · Int | on · 50 · 200 | Undo | 파일 저장 시점 로컬 히스토리(`NSQL_HOME/history` · 항목당 개수 · 전체 MB 상한 · 39 §3-3) |
| `grid.refetch_warn` | Bool | on | Grid | ORDER BY 없는 결과를 처음부터 다시 받아 교체했을 때 경고 토스트(결과 탭의 실행당 1회 · D-463 · `grid.refetch_confirm` 기본은 off로) |
| `ui.toast_button_secs` | Int 1~600(초) | 15 | Appearance | 버튼 있는 토스트 수명(D-464 · T-380 · 10초 초과라 `_secs` = 6-5 규칙) |

명명 확인 = 분류 접두 그대로(`editor.`·`grid.`·`ui.`) · 새 접두 `history.`는 로컬 히스토리 한 덩어리(Undo 분류 아래) · 시간 = 6-5(기본 15초 > 10초 → `_secs`).

### 6-34. 창 투명도 4키(11-06 · D-466 · nexa-dir3와 같은 이름 · [journal 11-06 §6](journal/2026-11-06.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `window.transparency` | Int 0~90(%) | 5 | Window | 활성 창 투명도(알파 = 255×(100−%)/100 · 0 = 불투명 · LAYERED 끔) |
| `window.transparency_blur` | Int 0~90(%) | 10 | Window | 앱 전체가 비활성일 때 투명도 |
| `window.dialog_keeps_active` | Bool | on | Window | 보조 창(설정·로그인 …)은 늘 활성 값 |
| `window.blur_grace_ms` | Int 0~2000(ms · HIDDEN) | 150 | Window | 포커스가 빠진 뒤 blur 값으로 바꾸기 전 유예(10초 이하 → `_ms` = 6-5) |

명명 확인 = Window 분류의 `window.` 접두 · 값 방향은 "투명도 %"(불투명도 아님 · 0 = 끔) · 성능 향상 모드(`perf.boost`)는 앞 둘을 0으로 덮는다(perf.rs BOOST).

### 6-35. 그리드 키 배지(11-07 · T-231 ③ · [87 §13-7](87-grid-data-editing.md) · [journal 11-07 §2](journal/2026-11-07.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `grid.col_key_icons` | Bool | on | Grid | 편집 가능한 결과의 행 식별 등급 배지 — 1급 = 키 열 머리 `KEY`(파랑 · 유형 배지 뒤) · 2급 = 모서리 칸 `RID`(파랑) · 3급 = 모서리 `ALL`(빨강) · 편집 불가 결과는 없음 |

명명 확인 = Grid 분류의 `grid.` 접두 · 켜고 끄는 표시 스위치(Bool).

### 6-36. 그리드 편집 서버 키 검사(11-07 · T-231 ④ · D-468 · [journal 11-07 §3](journal/2026-11-07.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `grid.edit_key_check` | Bool | on | Grid | 적용 전 바꾸거나 추가한 키 값이 표에 이미 있는지 서버에서 한 번 확인(1급 키 결과만 · 있으면 쓰기 0 · 키 맞교환도 거절 = 두 번에 나눠 적용) |

명명 확인 = 그리드 편집 키 묶음(`grid.edit_*`)에 붙임 · 동작 스위치(Bool).

### 6-37. 11-12 새 키(AI 13 · 포맷 1 · 5ba8e377 8개 포함 · [110 §16·§17](110-ai-assistant-plugin-design.md) · [95](95-sql-formatter.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `ai.prewarm` | Bool | on | AI | CLI 모드에서 작성 상자에 글을 치기 시작하면 CLI 프로세스를 미리 띄움(세션당 1회 · 요청 안 보냄 · [39 §3-3](39-resource-governance.md)) |
| `ai.show_result` | Choice auto\|manual | auto | AI | 턴 끝 마지막 답의 마지막 ```sql 조회문을 결과 그리드에 자동 실행(쓰기 제외 · 분할 창에서) |
| `ai.approval` | Choice changes\|app\|all | changes | AI | 승인 수준(D-602) · changes = DB 데이터 변경만 묻기 · app = 앱 쓰기도 · all = 행 데이터 동의도(종전) · 운영 보호 · 2단계는 불변 · 보호 키(AI가 못 바꿈) |
| `ai.guard_auto_write` | Choice off\|dml | off | AI | 비운영의 일반 변경(INSERT · WHERE 있는 UPDATE/DELETE) 자동 승인 · 운영에는 안 닿음 · 보호 키(AI가 못 바꿈) |
| `ai.guard_bulk_rows` | Int | 1000 | AI | 영향 행 수가 이 이상이면 일반 변경도 2단계 · 보호 키 |
| `format.table_alias_case` | Choice keep\|upper\|lower | keep | SQL 포맷 | 테이블 별칭·CTE 이름 + `별칭.컬럼` 참조의 대소문자 · kiros33 strict = upper |
| `ai.send_target` | Choice side\|tab | side | AI | 편집기 요청(설명·수정·최적화·첨부)을 보낼 곳 |
| `ai.error_offer` | Bool | **off**(b6ff48ba) | AI | 실행 오류 카드의 복사 버튼 왼쪽 [AI] |
| `notice.ai_error_offer` | Bool | on | 알림 | 첫 AI 턴 뒤 한 번 "[AI] 버튼 켜기" 추천 토스트(보이면 끔 · b6ff48ba) |
| `ai.replace_target` | Choice selection\|statement | selection | AI | 코드 블록 [교체] 대상 |
| `ai.diff_context` | Int | 3 | AI | 편집 승인 카드 변경 미리보기의 문맥 줄 수 |
| `ai.line_links` | Bool | on | AI | 답의 줄 번호를 밑줄 링크로 |
| `ai.prompt_explain` · `ai.prompt_fix` · `ai.prompt_optimize` | Text | (내장 문구) | AI | 편집기 요청 프롬프트 문구(비우면 내장) |

### 6-38. 11-19 새 키 3(다중 인스턴스 동기화 · [67 §9](67-project-workspace.md) · 73c238a8 · 그리드 복사 NULL ac394ae3 · 원격 메타 잠금 f00ba3a8)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `project.external_change` | Choice auto\|ask\|off | auto | 프로젝트 | 다른 인스턴스(또는 git pull)가 프로젝트 파일을 바꿨을 때 — auto = 항목 단위 병합 · ask = 본문 변경은 늘 띠로 · off = 병합 안 함(마지막에 저장한 쪽이 이김) · 이름·꼴 = 파일의 `file.external_change`와 같은 짝 |
| `grid.copy_null` | Choice blank\|shown\|null | **blank** | 결과 셋 | 그리드에서 복사할 때 NULL 셀 — blank = 빈 칸 · shown = `grid.null_text` 글자 · null = `NULL` · 범위 = 그리드 셀 복사(TSV · 머리글 포함 · CSV · 텍스트 · Markdown) · SQL·JSON 복사와 텍스트 보기 복사는 그대로 · ★ 기본 blank = 종전(NULL 글자 복사)과 달라짐(사용자 11-19) |
| `intel.dblink_remote_meta` | Bool | off | 코드 완성 | DB 링크 너머 원격 테이블 메타 조회 — **구현 전 잠금**(`PENDING_KEYS` · 설정 창 잠김 · `set` 거부 "not available yet") · 기능 = T-502(보류 · 사용자 지시 때만) |

### 6-39. 11-22 새 키 1(프로젝트 절대 경로 알림 · T-172 · D-188 · [73 §4-4](73-project-path-portability.md) · [journal 11-22 §15](journal/2026-11-22.md) · 브랜치 `feat/project-warn-absolute` · 검증·커밋 대기)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `project.ask_path_vars` | Bool | on | 프로젝트 | 열 때 자리 없는 경로 변수 묻기(T-172 ① · 12-05 · 73463e15) — 프로젝트를 열었을 때 이 PC에 폴더가 없는 경로 변수를 쓰고 있으면 경로 변수 창을 연다 · 끔 = 로그 한 줄만(창은 명령 `project.path_vars`로 언제든) · V1 홈 기본 = off |
| `extensions.decorations` | Bool | on | 확장 관리자 | 확장 장식(T-166 ② · 12-06 · 5284c0da · [131](131-ext-decorations.md)) — 끄면 모든 확장의 장식 층을 지우고 새 요청을 받지 않는다 · 확장 자체가 기본 꺼짐(`extensions.enabled`)이라 확장을 쓰는 사람에게만 영향 |
| `extensions.decoration_max` | Int 0~20000 | 5000 | 확장 관리자 | 확장 하나가 한 문서에 둘 수 있는 장식 범위 수(전 층 합 · 넘으면 남은 몫만큼 앞에서부터 받고 로그 한 줄) · 0 = 받지 않음 |
| `extensions.event_fuel` | Int 1000000~200000000 | 20000000 | 확장 관리자 | 확장 사건 처리기 한 번의 실행 한도(WebAssembly 연료 · T-587 · D-611 ④ · 12-29) — 큰 문서에서 확장이 "너무 크다"고 건너뛸 때 올린다 · 시간 상한이 함께 늘어난다(50 ms × 값 / 기본 · 50~500 ms) · 그 뒤에 연 문서부터(이미 건너뛴 문서는 닫았다 다시 열기) |
| `extensions.view_chars` | Int 0~1048576 | 30000 | 확장 관리자 | 본문이 이 글자 수 이상이면 확장에 **보이는 범위**만 준다(T-587 · 12-31 · `nx_host_get` 종류 2 · 사건 `view`) — 0 = 끔(늘 문서 전체) · 기본 30000 = 예제 확장의 전체 훑기가 기본 연료로 소진되기 시작하는 크기(같은 줄 모양에서 5만~6.3만 글자 사이 · 12-31 Windows Debug 실측)보다 여유 있게 아래 |
| `window.min_width` | Int 320~3000 | 720 | 창 | 주 창 최소 폭(논리 px · T-590 · D-611 ⑧ · 12-29) — 이보다 좁게 줄일 수 없다 · 기본 720 = 영어 · 미접속 상태줄 칸이 전부 들어가는 폭 672(한국어 551 · 12-29 Windows 헤드리스 실측) + 여유 · 더 낮추면 상태줄이 왼쪽 칸부터 뺀다(칩 · 안내와 겹치지 않는다) · 다음 실행부터 |
| `window.min_height` | Int 240~2000 | 400 | 창 | 주 창 최소 높이(논리 px · 같은 날) — 메뉴 · 도구줄 · 탭 · 상태줄과 편집기 몇 줄이 보이는 높이 · 다음 실행부터 |
| `project.warn_absolute` | Bool | on | 프로젝트 | 프로젝트 저장 때 절대 경로 알림 — 절대 경로로 남는 폴더·탭 경로(프로젝트 폴더 · 등록 폴더 · 홈 폴더 밖)가 있으면 로그에 한 줄(`StProjectAbsolutePaths`) · 이런 경로는 다른 자리·PC로 옮기면 따라오지 않음 · 저장은 막지 않음 · 끔 = 알리지 않음 |

### 6-40. 11-22 새 키 1(단축키 창 2단 코드 캡처 · T-98 · [journal 11-22 §17](journal/2026-11-22.md) · 브랜치 `feat/small-bundle-1122` · V2 ✓ · 커밋 대기)

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `ui.key_capture_chord_ms` | Int 0~5000 | 1200 | 모양(Appearance) | 단축키 창에서 첫 조합을 받은 뒤 둘째 조합(2단 코드 `ctrl+k, ctrl+u`)을 기다리는 시간 · 지나면 첫 조합 하나로 지정 · 0 = 기다리지 않음(종전 = 한 조합만) · 10초 이하라 `_ms`(94 §6-5) |

### 6-41. 11-22 새 키 9(구문 색 개별 덮어쓰기 · T-78 ⓑ · [journal 11-22 §17](journal/2026-11-22.md) · 커밋 1c675dab · V2 ✓)

> 이름 = §5 "색 = `*_color`" 규칙 · 라이트·다크 공용 한 벌 · 프리셋을 바꿔도 덮어쓴 값은 유지(빈 값으로 지워야 프리셋 색) — 셋 다 개발 판단(사용자 결정 후보).

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.syntax_keyword_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — keyword · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_string_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — string · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_comment_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — comment · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_number_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — number · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_datatype_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — datatype · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_function_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — function · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_bind_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — bind · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_delimiter_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — delimiter · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |
| `editor.syntax_command_color` | Text | "" | 편집기 | 구문 색 개별 덮어쓰기 — command · 빈 값 = 프리셋(`editor.color_preset`) 색 · `#RRGGBB` 또는 `#RRGGBBAA`(알파 무시 · 색 창 [고르기]는 8자리로 저장) · 형식 오류 = 프리셋 색 |

### 6-42. 11-22 값 형식 보충(기존 키 · T-119)

- `ext.rainbow_pairs.colors` = `#RRGGBB` 쉼표 목록(최대 8 · 형식 오류 항목 건너뜀 · `#RRGGBBAA`는 알파 버림 · 빈 값 = 테마 기본 6색) · 설정 창 카드 [선택…] → 색 창 목록 모드가 같은 꼴로 저장(브랜치 `feat/color-list-editor` · [journal 11-22 §17](journal/2026-11-22.md)).

### 6-43. 11-27 새 키 1(테이블 구조 편집기 · T-525 · D-322 · [119 §10](119-table-editor-design.md) · [journal 11-27 §10](journal/2026-11-27.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `tbledit.prod` | Choice(`allow` · `deny`) | allow | Explorer | 운영 접속의 테이블 구조 편집기 — allow = 운영 가드(확인 · 백업)와 함께 편집 · deny = 읽기 전용으로만 연다(머리에 "Production connection - structure editing is turned off") |

명명 확인 = 기능 접두 `tbledit.`(119 §7의 설계 이름 그대로) · 분류 = Explorer(진입점이 탐색기 메뉴) · **아직 없는 설계 키**(119 = `tbledit.sqlite_rebuild` · `tbledit.idle_secs` · `tbledit.max_tabs` · `tbledit.risk_check`는 11-28에 등재 = 6-44)는 그 기능을 만들 때 같은 접두로 등재한다(T-525 남음 ⑧ · ⑪ · 유휴 시간 = 10초 초과라 `_secs` = 6-5).

### 6-44. 11-28 새 키 6(테이블 구조 편집기 5 + 탐색기 1 · T-525 5차 · D-571 · [119 §10-8](119-table-editor-design.md) · [journal 11-28 §7](journal/2026-11-28.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `tbledit.enabled` | Bool | on | Explorer | 테이블 구조 편집기 — off = 구조 편집 · 새 테이블 명령이 탭을 만들지 않는다(상태줄 "The table editor is turned off (tbledit.enabled)") · 부하원 스위치 = [39 §3](39-resource-governance.md) |
| `tbledit.fold_names` | Bool | on | Explorer | 새로 적는 이름을 그 데이터베이스의 기본 대소문자로 접는다 — on = Oracle 대문자 · PostgreSQL 소문자(큰따옴표로 감싸면 적은 그대로) / off = 늘 적은 그대로(필요하면 인용해서 만든다) · 열린 탭에 즉시 반영 |
| `tbledit.add_row` | Choice(`end` · `after`) | end | Explorer | [추가]로 넣는 새 행의 자리 — end = 맨 끝 / after = 선택 행 아래(가운데 자리는 MySQL만 문장이 된다) · 열린 탭에 즉시 반영 |
| `tbledit.on_failure` | Choice(`keep` · `discard`) | keep | Explorer | 적용이 멈춘 뒤 적용되지 않은 편집 — keep = 탭에 남김(고쳐서 다시 적용) / discard = 서버에서 다시 읽고 버림 · 멈추는 것 자체(문장 하나씩 · 오류에서 멈춤)는 설정이 아니다 |
| `tbledit.risk_check` | Bool | on | Explorer | 적용 전 기존 데이터 검사(NULL 행 · 지울 컬럼의 값 · 중복 키를 세어 미리보기 머리에 싣는다) — off = 집계 질의를 보내지 않는다 · **운영 접속은 설정과 무관하게 늘 검사**(D-326) |
| `explorer.size_zero` | Choice(`show` · `hide`) | show | Explorer | 저장 공간이 아직 없는 객체(예: 새로 만든 빈 Oracle 테이블 · D-562)의 용량 칸 — show = `0B` / hide = 빈 칸 · 설정을 바꾸면 즉시 |

명명 확인 = 기능 접두 `tbledit.`(6-43과 같음 · `tbledit.risk_check`는 119 §7의 설계 이름 그대로) · `explorer.size_zero` = `explorer.sizes`(용량 표시) 곁의 표시 방식 · 여섯 다 기본값 = 종전 동작(D-571 "기본값 = 지금 동작") · 시간 값 없음(6-5 해당 없음) · 설정으로 열지 않은 것 = 재생성 금지 · 적용 직전 서버 재확인 · 문장 하나씩 · 오류에서 멈춤 · 운영 접속의 위험 검사(D-571).

### 6-45. 11-28 새 키 1(테이블 구조 편집기 · T-525 7차 · D-573 · [119 §10-10](119-table-editor-design.md) · [journal 11-28 §10](journal/2026-11-28.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `tbledit.index_name` | Text | `{table}_{columns}_{unique?u:}index` | Explorer | 새 인덱스의 자동 이름 틀 — `{table}` = 테이블 이름 · `{columns}` = 컬럼 이름을 `_`로 이은 것 · `{unique?A:B}` = 유니크면 A, 아니면 B · 그 밖의 글자와 모르는 `{…}`는 그대로 · 컬럼이 아직 없으면 겹친 `_`를 하나로 줄인다 · 빈 값 = 기본 틀 · 이름을 직접 고치기 전까지 컬럼 · 유니크를 따라 바뀐다 · 서버에서 읽은 인덱스의 이름은 건드리지 않는다 · 열린 탭에 즉시 반영(그 뒤에 만드는 인덱스 줄부터) |

명명 확인 = 기능 접두 `tbledit.`(6-43 · 6-44와 같음) · 대상 `index` + 속성 `name` · 시간 값 없음(6-5 해당 없음) · **기본값 = 새 동작**(종전 자동 이름 `<테이블>_IX<n>`을 대체 = D-573 사용자 지시 · 틀에는 순번 자리 표시가 없어 종전 꼴 그대로는 만들 수 없다 — 겹칠 때만 숫자 꼬리가 붙는다) · 전체 키 수 = 899(`nsql config list all` · tbledit 7).

### 6-46. 11-29 문구 변경(기존 키 1 · 새 키 0 · T-138 있음 신호 · [57 §2-1](57-explorer-refresh-after-ddl.md) T4 · [journal 11-29 §7](journal/2026-11-29.md))

| 키 | 무엇 | 종전 | 지금 |
|---|---|---|---|
| `meta.refresh_on_missing` | 라벨(en) | Refresh on object-not-found errors | Refresh when the tree disagrees with a statement |
| 같음 | 라벨(ko) | 객체 없음 오류 때 갱신 | 문장 결과와 트리가 어긋날 때 갱신 |
| 같음 | 설명(en) | When a statement fails with table/view not found but the explorer still lists that name, the tree is stale - reload that folder (at most once a minute per folder) | 앞 문장 그대로(… reload that folder.) + The same happens when a statement succeeds but its table is missing from the folders you have expanded (at most once a minute per folder, once per name) |
| 같음 | 설명(ko) | 문장이 테이블/뷰 없음으로 실패했는데 탐색기에는 그 이름이 있으면 트리가 낡은 것입니다 - 그 폴더를 다시 읽습니다(폴더당 1분에 한 번) | 앞 문장 그대로 + 문장은 성공했는데 그 테이블이 펼쳐 둔 폴더에 없으면 트리가 낡은 것입니다 - 그 폴더를 다시 읽습니다(폴더당 1분에 한 번 · 같은 이름은 한 번만) |

키 이름 · 종류(Bool) · 기본값(on) · 분류는 그대로 — 뜻만 넓어졌다(오류 쪽 못 찾음 신호 + 성공 쪽 있음 신호를 한 키로 켜고 끈다) · 이름의 `missing`은 "트리와 문장이 어긋남"의 두 방향을 함께 가리키게 됐다 · 이름 변경 · 마이그레이션 없음(`RESCALED` 해당 없음 · 시간 값 아님).

### 6-47. 11-29 새 키 1(그리드 편집 다시 읽기 묶기 · T-182 ⑥ · [87 §12-4-a](87-grid-data-editing.md) · [journal 11-29 §11](journal/2026-11-29.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `grid.edit_refetch_batch` | Int 1~200 | 50 | Grid | 적용 뒤 바뀐 행을 이만큼씩 한 문장(`UNION ALL`)으로 다시 읽는다 · 1 = 행마다 한 문장(종전) · 실제 조각 = 이 값 ∧ 900/키 열 수 · 사전 검사와 1행 보호에는 영향 없음 · `grid.edit_refresh = rows`일 때만 쓰인다 |

명명 확인 = 그리드 편집 키 묶음(`grid.edit_*`)에 붙임 · 개수 값(Int · 시간 아님 → 6-5 단위 규칙 해당 없음) · 라벨 "Grid: rows re-read per statement after apply" / "그리드: 적용 뒤 한 문장에 다시 읽는 행 수".

### 6-48. 12-02 새 키 1(보이지 않는 글자 코드 표시 · T-544 · D-575 · [journal 12-02 §3](journal/2026-12-02.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.invisible_codes` | Bool | on | 편집기 | 눈에 안 보이는 글자(줄바꿈 없는 공백 · 폭 없는 글자 · 제어 문자 · 다른 폭의 공백)를 `<0xa0>` 같은 흐린 코드로 그린다(Sublime Text) · 캐럿 · 선택 · 지우기는 한 글자 · off = 글꼴대로(빈칸 · 메모장처럼) · 편집기 탭만 |

명명 확인 = 편집기 표시 키 묶음(`editor.*`)에 붙임 · 사용자 지시 "이름은 적합하게" → `invisible_codes`(무엇을 · 어떻게 = 보이지 않는 글자를 코드로) · 라벨 "Show invisible characters as codes" / "보이지 않는 글자를 코드로 표시".

### 6-49. 12-06 새 키 1(SQLite 테이블 재생성 · T-525 132 S-6 · D-586 h · [132 §11-7](132-table-editor-stage2.md) · [journal 12-06 §14](journal/2026-12-06.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `tbledit.sqlite_rebuild` | Bool | off | Explorer | SQLite에서 `ALTER TABLE`로 못 하는 변경(타입 · NOT NULL · 기본값 · 제약 … · 뷰 이름 변경 = 12-06 54454051)을 테이블(뷰)을 다시 만들어 적용 — off = 종전처럼 "재생성 필요"로 막힘 · on = 한 트랜잭션 안에서 새 테이블 만들기 · 행 옮기기 · 원본 지우기 · 이름 되돌리기 · 행 수 · 외래 키 · 기대는 뷰를 검증해 하나라도 어긋나면 전부 되돌림 · 편집기가 재현하지 못하는 기능(CHECK · COLLATE · AUTOINCREMENT · 생성 컬럼 …)을 쓰는 테이블은 거절 · 다른 데이터베이스와 무관 |

명명 확인 = 기능 접두 `tbledit.`(6-43 · 6-44 · 6-45와 같음) · 119 §7 · 132 §9의 설계 이름 그대로(6-44 "아직 없는 설계 키"의 하나 = 이번에 등재) · 시간 값 없음(6-5 해당 없음) · **기본 off = D-320 원안**(132 §12 h · D-586 = 권장안으로 둠 · 사용자 확인 대기) · 라벨 "SQLite: re-create the table (or view) for changes ALTER TABLE cannot make" / "SQLite: ALTER TABLE로 못 하는 변경은 테이블(뷰)을 다시 만들어 적용"(뷰 = 54454051에서 덧붙임).

### 6-50. 12-06 밤 새 키 1(AI 파일 도구 · T-562 · D-587 · [110 §21](110-ai-assistant-plugin-design.md) · [journal 12-07 §1](journal/2026-12-07.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `ai.edit_in_tabs` | Bool | off | AI | off = AI가 편집 탭을 열거나 옮기지 않고 기준 폴더(프로젝트 파일 폴더 · 폴더 모드의 폴더 · 파일 모드의 그 파일 폴더) 안 파일을 디스크에서 직접 읽고 만들고 고친다(`read_file` · `write_file` · `edit_file`) · SQL이 아닌 파일을 탭으로 열거나 탭에서 고치는 호출과 `file.new` · `file.open` · `file.save_as`는 거절 · 만들거나 고친 파일은 대화에 링크 줄 · on = 종전처럼 탭으로 열어 고침(`write_file` · `edit_file` 거절) |

명명 확인 = 기능 접두 `ai.`(6-x의 `ai.max_tokens` · `ai.steer`와 같음) · 시간 값 없음(6-5 해당 없음) · 기본 off = 사용자 지정(D-587) · 문구 = 영역 열거형 `area/ai_files.rs`(D-581 · D-582 규칙) · 라벨 "Edit files in editor tabs" / "직접 편집 탭에서 수정".

### 6-51. 12-10 새 키 1(필터 값 목록의 서버 읽기 · T-284 · [journal 12-10 §6](journal/2026-12-10.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `grid.filter_server_values_max` | Int(10~100,000) | 1000 | Grid Filter(`grid.filter_server` 옆) | 부분 결과의 값 목록에서 [서버에서 값 읽기]가 가져오는 고유 값 상한 · 닿으면 목록에 "값이 더 있음" |

명명 확인 = 기능 접두 `grid.` · 상한 = `<대상>_max`(같은 무리 `grid.filter_values_max` · `grid.filter_list_max`와 맞춤 · 6-x 규칙의 `max_<대상>`보다 무리 일관 우선) · 시간 값 없음 · 문구 = 영역 열거형 `area/grid_filter.rs`(D-581).

### 6-52. 12-29 새 키 2 · 종류 변경 1(동일 출현 T-593 · DB 전환 보관 T-275 D3 · D-612 ② · [journal 12-29 §20 · §21](journal/2026-12-29.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.highlight_selection` | Bool → **Choice**(off · line · multiline) | multiline | Editor | 선택과 같은 글의 다른 출현 테두리 — line = 한 줄 선택만 · multiline = 여러 줄 블록까지 · 옛 값 on/true/yes/1 → multiline · false/no/0 → off(값 별칭 `VALUE_ALIASES` · 읽는 쪽에서 받는다 · 파일은 다시 쓰지 않는다) |
| `editor.occurrence_max_chars` | Int(1~5000) | 500 | Editor(위 키에 종속 = off 면 잠김) | 선택이 이 글자 수 이하일 때만 다른 출현을 찾는다(종전 고정 200) |
| `explorer.db_keep` | Int(0~16) | 4 | Explorer | SQL Server 에서 떠난 DB 의 객체 목록 보관 수 — 되돌아오면 바로 보이고 뒤에서 다시 읽는다 · 0 = 보관하지 않음(종전 = 비우고 다시) · 접속을 끊으면 버림 |

명명 확인 = 기능 접두 `editor.` · `explorer.` · 상한 = `occurrence_max_chars`(같은 무리 `editor.occurrence_*`와 맞춤) · 개수 = `db_keep`(D-612 ② 의 이름 그대로) · 시간 값 없음 · 종류가 바뀐 키의 옛 값은 6-x "값 별칭"으로(키 이름은 그대로) · 문구 = 영역 열거형 `area/set_editor.rs` · `area/set_mssql.rs`(D-581).

### 6-53. 12-29 새 키 1(완성의 미확인 객체 · T-264 S5 · S7 · D-612 ④ · [96 §6](96-object-links.md) · [journal 12-29 §25](journal/2026-12-29.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `intel.unverified_objects` | Choice(hide · dim) | hide | Intel(`intel.enabled`에 종속) | 그 탭이 보는 메타를 그 탭의 계정 혼자 읽은 것이 아닐 때(칸 공유 · 같은 카탈로그의 다른 계정 칸 · 자격 재결합 뒤) 현재 스키마 · PUBLIC · 사전 밖의 객체 후보 — hide = 뺀다 · dim = 같은 일치 등급의 맨 아래에 "unverified" 표시와 함께 |

명명 확인 = 기능 접두 `intel.` · 대상 = `unverified_objects`(96 §6 의 "미확인") · 값 = 동작 이름(hide · dim) · 시간 값 없음 · 문구 = 영역 열거형 `area/set_intel.rs`(D-581 · 새 영역 21). 라벨 자체를 흐리게 그리는 것은 하지 않았다(nexa-ui 메뉴 항목 변경 필요 · 사용자 결정 대기) — 지금의 dim 은 오른쪽 설명 칸의 표시다.

### 6-3. 설정 창 규칙(구현)
- 카드 순서 = **그룹 → 카테고리 → 접두 묶음(그 접두가 처음 등재된 자리 순) → 등재 순**(`display_order`) — 검색 결과도 같은 순.
  - ★ **종속 설정은 부모 바로 아래**(12-30 · T-186 · 8a5d9f3f): `DEPENDS` 첫 줄의 부모가 **같은 분류**에 있으면 그 부모 바로 아래로 온다(형제끼리는 위 순서 그대로 · 손자는 자식 아래 · 부모가 다른 분류면 옮기지 않는다) · `REGISTRY` 배열은 그대로이고 순서 표만 계산한다 · 설정 창은 종속 카드의 **제목만** 깊이 × 14px 들여 쓴다(설명 · 컨트롤 · 키 이름 자리는 그대로 · 검색 결과는 들이지 않는다 · `nsql_settings::depend_depth`) · **`nsql config list` 도 같은 함수로 정렬**한다(설정 창과 순서가 같다) · 시험 `dependents_sit_right_under_their_parent` · 덤프 `indent <키> <깊이>`.
- 키 이름 오른쪽 **복사 버튼**(글꼴 높이 · 클릭 = 키 복사 → ✓ → `ui.copy_feedback_ms` 뒤 원복 · Shift/Ctrl(⌘)+클릭 = 보이는 설정 전부 `# 카테고리 › 라벨` + `키=값` 형식으로).
- **고급**(`is_advanced` = HIDDEN ∪ DBMS 그룹 ∪ `ADVANCED` 표) — Advanced 스위치(라벨 오른쪽) 꺼짐 = 숨김 + 목록 위 "고급 설정 N개 숨김" 한 줄 · 켜짐 = 키 이름 강조색.

## 7. 성능·기능 영향
- 정렬은 카드 재구성 때 한 번(500키 × 튜플 비교 · μs 단위) · 그리기 비용 0 추가(복사 버튼은 카드당 아이콘 하나).
- 마이그레이션은 파일 읽기 때 `unknown` 목록만 훑는다(옛 키가 없으면 0).
- 기능: 키 계약은 `RENAMED`로 보존(CLI `config get/set 옛키` = 새 키로 통함 · `canonical_key`).

## 8. 설정 종속(잠금) 규칙(10-27 · 145차 win · T-443 · D-367)

- **원천** = `nsql_settings::DEPENDS: &[(자식, 부모, Dep)]` + `Dep`(`On` · `NotEmpty` · `Eq(값)` · `Ne(값)`) + `locked_by_chain` — 설정 창은 잠긴 카드를 흐리게 그리고 편집을 막는다(`prefs_win.rs`). **CLI `nsql config set`은 잠김과 무관하게 쓴다**(값을 미리 넣어 두는 길 · 종전 규약).
- **등재 기준** = 마스터가 꺼지거나 특정 값이 아니면 **아무 효과도 없는 키**만 등재한다 — 기능 스위치(`*.enabled` · `*_enabled` · `*.on`) 아래 세부 키 · 모드 값에서만 쓰이는 키(`=값` · `≠값`) · "0 = 끔"인 수치 아래 키(`Ne("0")`).
- **공용 키는 등재하지 않는다** — 다른 기능도 읽는 키를 한 기능의 스위치에 걸면 그 기능을 쓸 수 없게 된다. 예 = `intel.alias_style`·`alias_upper`(Generate SQL·CLI 공용 · D-367) · `intel.min_chars`·`key_passthrough`(결과 조건 바 완성 공용) · `editor.pair_*`(강조·이동 공용 코어) · `probe.stale_secs`(실행 전 생존 판정) · `connect.reconnect_same`(명시적 접속 규칙) · `vars.cli_global`(CLI가 따로 읽고 씀) · `perf.mode` 아래(개별 값이 프리셋보다 우선 · 강제 잠금은 boost뿐).
- **부모는 실제로 막는 키** — 같은 접두의 상위가 아니라 그 키를 읽는 코드 분기의 조건이 부모다(예 `objlink.card_buttons`·`hover_ms` ← `objlink.tooltip` · `file.external_poll_ms` ← `file.external_check = focus_poll`) · 확인 = 사용처 grep(`settings.get/flag("키")`가 어느 `if` 안에 있나).
- **사슬** = 조상 중 하나라도 조건을 못 채우면 잠김(깊이 8) · ★ **부정 조건(`Eq("off")` · `Ne`)은 부모 잠김을 물려받지 않는다** — "부모가 꺼졌을 때 쓰이는" 키가 조부모 때문에 잠기는 모순 방지(예 `tabs.close_select` ← `tabs.close_use_history = off`: `tabs.history`를 꺼도 열림).
- **값 목록 조건 확인** — `Eq`/`Ne`의 값이 그 키의 선택지(`*_OPTS`)에 실제로 있어야 한다(없으면 절대 안 잠기거나 늘 잠김 · 10-27 `explorer.mssql_system_dbs` ← `Ne("off")` 사례) · Int 부모에 `NotEmpty`는 의미 없음(`Ne("0")`).
- **표 한계(보류)** = 부모 1개뿐(부모 둘 중 하나 = `editor.desc_inline_*` · `ext.sqlfmt_kiros33.outlier_chars`) · 값 목록 조건 없음(`mysql.tls_ca` ∈ {verify_ca, verify_identity}) — 필요해지면 `Dep::Any(&[..])`·부모 목록으로 확장.
- **시험** = `depends_table_is_sound_and_locks_alias_style`(모든 자식·부모가 레지스트리에 있음 · 자기 참조·순환 없음 · 사슬 · 부정 조건 · alias_* 열림) — 새 키를 등재하면 이 시험이 같이 지킨다.
- **새 설정 키를 만들 때** = 마스터 아래 세부 키면 같은 커밋에 `DEPENDS` 한 줄 · 공용이면 등재하지 않고 설명(`Desc*`)에 "~에도 적용"을 적는다.

## 9. 런타임 overlay 층(10-27 · 148차 win · D-369)

- **무엇** = 확장이 기본 설정을 덮어쓸 때만 쓰는 메모리 층(nsql-settings `overlay`) — `get`/`effective`가 사용자 값보다 **먼저** 본다 · 파일에 저장하지 않는다(`save`·`is_modified` 영향 0) · 설정 창·`settings.conf`의 사용자 값은 그대로 남는다.
- **들어가는 길은 하나** = `Settings::set_overlay(owner, key, val)` — 레지스트리에 있는 키 · 형식 검증 · 읽기 전용 거절 · 확장 메타 `settings_write` 선언(자기 접두 `ext.<id>.`는 늘 허용) · 호출당 16개 · 재귀 상한 3.
- **나가는 길** = 확장이 꺼지거나 내려가면 `clear_overlay(owner)` + 그 키 재적용 — 사용자 값으로 즉시 원복("overlay cleared" 로그).
- **동적 키 승격** = 확장 메타 `settings`로 등재되는 키는 기동 때 아직 레지스트리에 없어 `unknown`에 들어간다 → 등재 직후 `adopt_unknown()`이 값으로 올린다(검증 · 로그 "adopted"). 등재 뒤 메모리로 바꾼 거울 키(`ext.<id>.use`)는 **바로 저장**한다(10-28 결함 B).
- **금지** = overlay로 파일 값을 바꾸는 우회 · 확장이 레지스트리 밖 키를 쓰는 것 · 사용자 값을 지우는 것.

### 6-54. 12-29 새 키 1(필터 값 목록 만들기의 시간 예산 · T-284 · [103 §3-0](103-filter-values-and-fetch-under-filter.md) · [journal 12-29 §30](journal/2026-12-29.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `grid.filter_values_budget_ms` | Int(1~1000) | 30 | GridFilter(`grid.filter_enabled`에 종속) | 열 필터의 값 목록을 만들 때 한 번에 쓰는 최대 시간 — 넘으면 다음 프레임에 이어 만들고 그동안 팝업에 "Computing n/N" |

명명 확인 = 기능 접두 `grid.filter_` · 대상 = `values`(값 목록) · 뜻 = `budget` · 단위 접미 `_ms`(기본 10초 이하 = ms · §6-5) · 문구 = 영역 열거형 `area/grid_filter.rs`(D-581).

### 6-55. 12-30 새 키 1(동시 편집 칸 배치 · T-135 · e0b4c82a · [journal 12-29 §34](journal/2026-12-29.md))

| 키 | 종류 | 기본 | 분류 | 뜻 |
|---|---|---|---|---|
| `editor.split_layout` | Choice(columns · rows · grid) | columns | Editor(`editor.split_max` 바로 뒤) | 탭 바 Shift/Ctrl+클릭으로 고른 칸을 열(종전) · 행(위아래) · 격자(두 행: 앞 절반 윗줄 · 나머지 아랫줄)로 놓는다 · 즉시 반영 |

명명 확인 = 기능 접두 `editor.split_`(기존 `editor.split_max` 와 같은 묶음) · 대상 = `layout` · 값 = 배치 이름(columns · rows · grid) · 시간 값 없음 · 문구 = 영역 열거형 `area/set_editor.rs`(D-581) · 기본값이면 종전과 같다.
