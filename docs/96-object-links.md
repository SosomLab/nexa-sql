# 96. Ctrl 객체 하이퍼링크 + 설명 툴팁(T-256 · 객체 척추의 편집기 마디)

> **요청**(사용자 09-29): *"SQL 구문의 위치와 Alias를 기반해서 테이블, 컬럼 여부를 판단하고 해당 항목에 대한 Description 정보를 Tooltip으로 표시 · 표시 위치는 대상 텍스트의 우상단(설정) · 표시 여부 설정(기본 표시) · CTRL 키를 누르고 있을 때만 동작 · 객체(테이블·프로시저·뷰·컬럼 등)는 하이퍼링크 형태 · 좌클릭 = Description 클립보드 복사(나중에 다른 기능으로 변경 예정) · 우클릭 = 팝업 메뉴 '설명 복사' · CTRL 누르면 SQL 분석으로 하이퍼링크 대상 선별 + 클릭 이벤트 매핑 · 성능향상모드에서는 꺼짐 · 파일 용량 레벨에 따라 자동 꺼짐."*
>
> 자리 = [77 데이터 작업대 구조](77-data-workbench-architecture.md) **객체 척추**의 편집기 마디(편집기의 이름 → `ObjectRef` → `MetaStore` → 동작). 코드 = `crates/nexa-sql/src/app/objlink.rs` · nexa-ui 93차 `TextBox::set_link_marks/set_link_hot/index_at_point`.

## 0. 결론 한 장

| 항목 | 규칙 |
|---|---|
| 켜지는 조건 | **Ctrl(맥 ⌘)을 누르는 동안**만 · `objlink.enabled`(기본 켬) · 구문 SQL 탭만 · **향상 모드·큰 파일 모드에서도 동작**(표시만 `none`으로 고정 · 아래 표시) · 큰 파일 모드(L1+) 또는 문서 크기 > `objlink.max_kb`(기본 512 KB · 0 = 무제한) = **부분 분석**(보이는 구간을 앞뒤 `;`까지 넓힘 · 스크롤로 구간을 벗어나면 다음 hover에서 재분석) |
| 무엇이 링크인가 | **관계 자리**(`FROM`·`JOIN`·`INTO`·`UPDATE`·`TABLE`·`DESC`·`TRUNCATE`·`USING` 뒤 · `FROM` 목록의 `,` 뒤) = 테이블/뷰 · **`별칭.이름`** = 그 별칭 테이블의 컬럼 · **`스키마.테이블`**/**`스키마.테이블.컬럼`** = 카탈로그에서 관계로 확인될 때 · **`이름(`** = 카탈로그의 프로시저/함수/패키지일 때(내장 함수 `NVL`·`SUM` 등은 아님) · **`패키지.루틴`** · 접두 없는 이름 = 문장의 별칭 테이블 중 **컬럼을 가진 첫 테이블**(컬럼이 안 읽혀 있으면 요청만 하고 이번엔 링크 아님) |
| 링크가 아닌 것 | 키워드 · 별칭 자체(`a` · `b`) · CTE/파생 테이블 이름 · 파생 컬럼 중 **원본을 못 정하는 것**(식·집계·리터럴 · ★ 11-19부터 `[q.]col [AS x]` 꼴은 원본 실테이블 컬럼으로 링크) · 한정자 토큰(`a.` 의 `a`) · 문자열·숫자·바인드·주석 |
| 표시(2차 · 사용자 09-29) | `objlink.display` = **`hover`(기본) = 마우스 아래 링크 하나만 밑줄(1 px)** · `all` = Ctrl 동안 전부 · `none` = 그리지 않음(툴팁·클릭은 동작 · 다시 그리기 0) · 향상 모드(`perf::BOOST`)와 큰 파일 모드는 **`none` 고정** · 커서 아래 링크 = 글자도 링크 색 · 툴팁 = `종류 이름` 한 줄 + 설명(코멘트 · 없으면 "(설명 없음)" · 미확인 = "(현재 연결에 없는 객체)") · 자리 = 링크 글자 기준 `objlink.tooltip_pos`(**우상단** 기본 · 좌상단/우하단/좌하단) · 창 밖으로 안 나감(nexa-ctl `draw_tooltip_in` 안전망 · 61 §2-2) · `objlink.tooltip`(기본 켬) |
| 정상 / 미확인 | 링크는 구조(자리·별칭)로 판정하되 **현재 연결의 메타에서 확인**되면 정상(`known`) · 객체 자리인데 메타에 없으면 **미확인**(설명을 가져올 수 없음) → 각각 색·두께·모양 따로: 정상 `objlink.line_color/line_width/line_style`(기본 테마 강조색 · 1 px · 실선) · 미확인 `objlink.bad_color/bad_width/bad_style`(기본 **밝은 벽돌색 `#B7472A`** · 1 px · 물결) · 모양 = 실선·대시·점선·물결·대시 물결 · 컬럼 목록을 아직 모르는 테이블의 컬럼은 일단 정상 → 메타가 오면(스냅숏 `stamp`) 다시 판정 |
| 클릭 | 좌클릭 = **설명을 클립보드로**(상태줄 "X 설명 복사됨: …" · 설명 없음 = 안내) · **Shift+좌클릭 = `이름 - 설명`**(테이블 = `테이블 - 설명` · 컬럼 = `테이블.컬럼 - 설명` · 스키마 접두 = `objlink.show_schema` · 설명 없음 = 이름만 + 안내 · 사용자 09-29) · 우클릭 = 메뉴 **"설명 복사" · "이름 - 설명 복사"** · 링크 위 클릭은 편집기로 가지 않는다(캐럿 이동 없음) · 링크 밖은 그대로 편집기 |
| 메타 원천 | 탐색기 메타 스냅숏 **단일 원천**(`ExplorerSet::meta_view` · 76·79·85) — 설명 = 객체 코멘트(`ObjEntry.comment` · `TableDetail.comment`) · 컬럼 코멘트(`ColEntry.comment` · L2 코멘트 워머 `col_comments` · 상세 `col_comments`) · 없으면 **지연 요청**(테이블 상세 `request_detail` · 컬럼 `request_columns`) → 다음 hover/그리기에서 채워짐(61 §1-8) |
| 비용 | Ctrl을 **누른 순간 1회** 스캔(렉서 + 문장별 `context_at` 1회 + 심볼 조회) · 본문/탭/메타 stamp/표시 방식이 바뀌면 다음 마우스 이동에서 재스캔 · 부분 분석은 보이는 구간 ± 문장 경계(최대 64 K 글자씩)만 · `none`은 툴팁이 켜져 있을 때만 다시 그림 · Ctrl을 떼면 전부 걷음(비용 0) · 우클릭 메뉴는 `open_menus` 비트 4096(팝업 배타 게이트) |

## 1. 분석 규칙(`objlink::scan` · 순수 함수)

토큰은 nsql-format 렉서(주석·문자열·힌트·바인드 구분 · 바이트 구간)를 쓰고, 별칭 표는 nsql-script `intel::context_at`를 **문장마다 한 번**만 부른다(같은 문장의 토큰은 캐시). 절 추적은 괄호 깊이별로(`FROM` 목록의 `,` 판정). 호스트 메타는 `Resolver` 포트(`object_class` · `has_column`)로만 묻는다 — 시험은 가짜 해석기로 돈다.

- ★ **10-21 서브쿼리 안 별칭**(134차 win · 사용자 "서브쿼리 안 `T1.컬럼` 설명 라벨이 없다"): 별칭 표 = nsql-script `alias_table_deep`(괄호 그룹마다 재귀 · 바깥 먼저 · 같은 이름 = 바깥이 이김) → `( … ) S` 안 `T1.컬럼`/`T2.컬럼`도 Column 링크 · 시험 `alias_columns_inside_subquery_are_linked`.
- ★ **11-19 범위 별칭 · 파생 컬럼 원본 추적**(T-491 · 사용자 QA "같은 별칭 A를 블록마다 쓰면 엉뚱한 테이블 설명"): `StmtScope`(문장당 낱말 1회 · 괄호 블록당 `alias_table_scoped_in` 1회 · 문장 원문 전달) → **토큰 위치의 범위 별칭**(캐럿 블록부터 바깥으로 · 같은 이름 = 안쪽이 이김 · 형제 서브쿼리 안 보임 = 완성과 같은 규칙 · [76 §21](76-intellisense-and-outline.md)) · 인라인 뷰 컬럼(`S.X`)은 `Derived.origin`으로 **원본 실테이블 컬럼**에 링크(식·리터럴 = 링크 없음) · 시험 `same_alias_in_each_block_links_to_its_own_table` · `alias_columns_inside_subquery_are_linked` 기대 4 → 7(바깥 `S.` 컬럼도 원본으로) · 종전 문장 전체판 `context_at_flat`은 objlink에서 더 안 씀. [journal 11-19 §3](journal/2026-11-19.md).
- ★ **11-19 4차 가지 단위 별칭**(79897a93 · [76 §21](76-intellisense-and-outline.md)): 같은 괄호 층이라도 UNION·INTERSECT·MINUS·EXCEPT·`;`로 나뉜 **가지마다** 별칭을 따로 해석(`StmtScope` 캐시 열쇠 = (괄호, 마지막 가름 낱말)) — UNION 가지·PL/SQL 블록 안 형제 DML의 같은 별칭이 엉뚱한 테이블 설명을 보이지 않는다.

| 자리 | 판정 | 링크 종류 |
|---|---|---|
| `FROM t` · `JOIN s.t` · `INSERT INTO t` · `UPDATE t` · `TRUNCATE TABLE t` · `FROM a, b` | 관계 자리 · CTE/파생 이름 제외 · `USING (`는 제외 | Table(`schema` 선택) |
| `a.col`(a = 별칭) | `resolve_alias` → 테이블(local 제외) | Column(owner = 테이블) |
| `s.t.col` | `object_class(s, t)` = Relation | Column |
| `s.pkg.proc` · `pkg.fn(` | Package | Routine(owner = 패키지) |
| `s.t`(관계 자리 아님) | `object_class(s, t)` = Relation/Routine | Table / Routine |
| `fn(` | `object_class(None, fn)` = Routine/Package | Routine |
| `col`(접두 없음) | 별칭 테이블 중 `has_column` 첫 것 | Column |

범위는 **문자 인덱스**(편집기 불변식 · 바이트 → 문자 증분 변환) · 한정자 사슬 전체(`a.col`)가 한 링크.

**정상/미확인 판정**(`Link.known`): 관계 자리 테이블 = `object_class` Relation이면 정상 · 별칭 컬럼 = 테이블이 Relation이고 `has_column` ≠ `Some(false)`(컬럼 목록 미확정 `None`은 정상 취급 · 호스트가 요청) · 카탈로그로 확인해 링크가 된 것(루틴 · `s.t` · 접두 없는 컬럼)은 늘 정상. 접속이 없거나 다른 연결이면 관계 자리 이름은 전부 미확인 = "구조적으로 객체인데 설명은 없다"(사용자 09-29 · SQLite Demo 연결에서 `DEMO_JOB`).

## 2. 설정(`objlink.*` · 분류 Editor ▸ Object Links)

| 키 | 기본 | 뜻 |
|---|---|---|
| `objlink.enabled` | on | Ctrl 동안 링크(향상 모드·큰 파일 모드에서도 켜짐 · 표시만 none) |
| `objlink.display` | hover | 밑줄 표시 방식 all/hover/none · **`perf::BOOST` = none 강제** · 큰 파일 모드 = none |
| `objlink.tooltip` | on | 설명 툴팁·hover 카드 표시 · **강제 끔 = 향상 모드(`perf` FORCED · 카드 자체 안 뜸 · 10-13 · 종전엔 밑줄만 껐음) · 큰 파일 모드 · 문서 > `editor.inline_ctrl_off_kb`(2048 KB)** · 판정 한 자리 `objlink_tooltip_on()`(머무름·열 머리 카드·툴팁 그리기 4곳 공통) |
| `objlink.tooltip_pos` | top_right | 툴팁 자리(top_right/top_left/bottom_right/bottom_left) |
| ~~`objlink.click`~~ → **Ctrl 키 분류 `ctrl.*`**(10-20 D-313 · RENAMED `objlink.click`→`ctrl.click` · 옛 값 copy/reveal 1:1) | — | **Ctrl 클릭 3키**: `ctrl.click` = **caret(기본)** 다중 캐럿 추가/제거 \| copy 설명 복사 \| reveal 객체 탐색기에서 보기(못 풀면 복사) · `ctrl.right_click` = **editor(기본)** 편집기 메뉴 \| link_menu 링크 메뉴(설명 복사 · 이름 - 설명 복사 · 탐색기에서 보기) · `ctrl.shift_click` = **name_desc(기본)** `이름 - 설명` 복사 \| desc 설명만 \| editor 편집기로 · 순수 판정 `ctrl_click_arms_link(click, shift_click, shift)` · `ctrl_rclick_links`(MC/DC) · 밑줄·툴팁·hover 카드(설명 복사 버튼)·F4는 그대로 · 경과 = D-312(10-20 `objlink.click` off 기본) → D-313(분류 분리) |
| `objlink.hover_ms` | 700 | **머무름 툴팁**(10-05 · T-179 ③ 첫 걸음): Ctrl 없이 포인터가 객체 이름 위에 이만큼 머물면 설명 툴팁만(밑줄·클릭 동작 없음) · 0 = 끔(Ctrl 때만) · 범위 0~5000 · 77 §1-3의 `intel.hover_ms` 자리이나 키는 `objlink.*` 묶음 |
| `objlink.card_buttons` | on | **hover 카드 동작 버튼**(10-06 · T-179 완료): 머무름 툴팁 아래 버튼 셋(객체 탐색기에서 보기 · 데이터 200행 보기 · 설명 복사) · 포인터가 카드로 옮겨 가도 유지 · 버튼 실행 뒤 닫힘 · off = 종전 글만 툴팁 |
| `objlink.show_schema` | off | 툴팁·상태줄 이름에 스키마 접두(`APPDB.TB_ORDER`) · 끄면 이름만(컬럼 = `테이블.컬럼`) — 사용자 09-29 |
| `objlink.line_color` | (빈 = 테마 강조색) | 정상 객체 밑줄 색 `#RRGGBB` |
| `objlink.line_width` | 1 | 정상 객체 밑줄 두께 px(0~4 · 0 = 밑줄 없음) |
| `objlink.line_style` | solid | 정상 객체 밑줄 모양 solid/dashed/dotted/wavy/wavy_dashed |
| `objlink.bad_color` | `#B7472A` | 미확인 객체 밑줄 색(밝은 벽돌색 · 빈 = 테마 danger) |
| `objlink.bad_width` | 1 | 미확인 객체 밑줄 두께 |
| `objlink.bad_style` | wavy | 미확인 객체 밑줄 모양 |
| `objlink.max_kb` | 512 | 이 크기 넘는 문서는 **보이는 부분만** 분석(0 = 무제한) · 큰 파일 모드는 늘 부분 |

- (10-13) Ctrl 홀드 깃발은 줄 끝 설명·북마크 라벨 표시([111](111-inline-labels-and-ctrl-hold.md) · T-337·T-338)와 **공유**한다 — 두 번째 Ctrl 판정을 만들지 않는다.

## 3. 배선(39 §3 부하원 · 30 §2 부품)

- 사건: `ModifiersChanged` → `objlink_sync`(켜기/걷기) · `MouseMove` → `objlink_hover`(본문·탭 바뀌면 재스캔 · hot 갱신 · 메타 선요청) · `MouseDown/RightDown` → `objlink_click`(링크 위면 소비) · `route_objlink_menu`(메뉴 모달 · 바깥 클릭 = 닫고 통과) · 설정 `objlink.*` 변경 → `objlink_sync`.
- 그리기: 툴팁 본문·자리는 **표면을 빌리기 전에** `objlink_tip`으로 셈하고 팝업 층에서 `paint_tip`(nexa-ctl `draw_tooltip_in` · 원하는 좌표를 0×0 기준으로 역산) + `objlink_menu.paint`.
- nexa-ui 93차: `TextBox` `link_marks`/`link_hot`(밑줄·강조색 · 바뀌었을 때만 true) · `index_at_point`(점 → 글자 경계 · 본문 밖 None). **94차**: `link_marks` = `(시작, 끝, known)` · `LinkStyle{color, width, line: LinkLine}` 두 벌 `set_link_styles(ok, bad)` · 모양 그리기 `draw_link_line`(실선·대시 4/2·점 w/2w·물결 = 삼각파 주기 4 px 진폭 2 px·대시 물결 = 2주기 그리고 1주기 비움 · `fill_rect`만) · `visible_range()`(마지막 그리기의 보인 글자 구간 · 부분 분석의 창).
- 표시 방식은 편집기에 넣는 `link_marks`로 구현: `all` = 전부 · `hover` = hot 하나만 · `none` = 빈 목록(hot도 None · 글자 색 안 바꿈). 스타일은 `App::apply_objlink_style`(기동 · `objlink.*` 변경)이 전 탭에 적용(`Editors::set_link_styles` · 새 탭도 물려받음).

## 4. 시험

- 단위: `app::objlink::tests` 3(테이블·컬럼·루틴·패키지·접두 없는 컬럼·내장 함수 제외·별칭/키워드 제외 · 스키마 한정 · CTE 제외 · 문자 인덱스 범위(한글 앞) · **미확인 판정** = 메타에 없는 테이블·그 컬럼·확인 테이블의 없는 컬럼 = `known=false` · 컬럼 미확정 테이블 = 정상) · nsql-settings/i18n 등재 시험 · nexa-ctl `textbox::link_marks_change_detection`(known 차이도 변경 · 스타일 변경 감지 · 그리기 전 `visible_range` None).
- 실기(사용자): ① SQL 탭에서 Ctrl 누른 채 마우스를 이름 위로 → **그 링크만** 1 px 밑줄(기본 hover) · `objlink.display=all`이면 Ctrl 순간 전부 ② 메타에 있는 테이블 = 강조색 실선 · 없는 이름(예: 다른 DB의 테이블) = **벽돌색 물결** + 툴팁 "(현재 연결에 없는 객체)" ③ 링크 위 = 우상단 툴팁(코멘트) ④ 좌클릭 → 상태줄 "복사됨" · 붙여넣기 = 설명 ⑤ 우클릭 → "설명 복사" ⑥ Ctrl 뗌 → 밑줄 사라짐 ⑦ `perf.boost` 켬 → 밑줄 없음(설정 창 display 잠김)이지만 Ctrl+hover 툴팁·클릭은 동작 ⑧ 큰 파일(L1) 탭 → 같음(보이는 부분만 분석) ⑨ 정상/미확인 색·두께·모양 5종 바꿔 보기 ⑩ 툴팁 위치 4종 · 창 모서리 근처에서 잘리지 않음.

## 6. 세션 권한 · 서버별 메타(사용자 09-30 · 설계 원칙)

**원칙** — 메타데이터는 **서버별 1벌**(같은 서버의 연결 N개가 한 저장소를 쓴다 · 수집·접근은 접속한 계정으로) · 그러나 **보이는가는
세션 계정 기준**: 현재 세션에 권한이 없는 행위·설명·객체 접근이 **허용되는 것처럼 보여서는 안 된다**.

| 상황 | 결과 |
|---|---|
| APPDB 세션에서 `trx_demand`(APPDB에 없음 · EDU01에 있음) | **미확인**(벽돌색 · "현재 연결에 없는 객체") — 스키마 없는 이름은 세션의 현재 스키마 + PUBLIC에서만 |
| EDU01 세션에서 `trx_demand` | 정상 + 설명 |
| APPDB 세션에서 `EDU01.trx_demand` | APPDB 계정이 그 메타를 수집했다면(= 권한이 있어 보였다) 정상 + 설명 · 다른 계정이 수집한 것이면 미확인 |
| DB1·DB2 동시 접속 · DB2가 DB1 스키마를 수집 · DB1 세션이 DB2 스키마를 봄 | 메타에는 있지만 DB1 세션에는 **없는 객체** |

**규칙(`schema_visible` · 순수)** = 객체 스키마가 ① 세션의 현재 스키마(서버 답 `current_schema` → 접속 `?schema=` → 사용자) ② `PUBLIC`
③ 그 서버 메타를 **세션 계정이 수집**했을 때(`ExplorerSet::meta_account` = 칸의 메타 세션 사용자 · 사전 뷰 `ALL_*`·`has_table_privilege`가 이미
그 계정의 권한으로 걸러 준다) 중 하나. 판정(`scan`) · 설명(`objlink_describe`) · 선적재(`objlink_prefetch`)가 `objlink_resolve` 한 길.
현재 스키마 = `RunEvent::Connected.schema`(`Sess.cur_schema`) — 사용자 이름 ≠ 기본 스키마인 계정(로그온 트리거)도 맞는다. **현재 스키마를 모르면 스키마 생략 이름은 없음**(전 스키마 폴백 금지 · 09-30 "엄격하게").

**DBMS별** — Oracle: 스키마 = 사용자 · `SYS_CONTEXT('USERENV','CURRENT_SCHEMA')` · PUBLIC 시노님 · 다른 스키마 객체는 GRANT/롤이 있어야(수집 계정
기준으로 근사). SQL Server: 스키마 = `SCHEMA_NAME()`(기본 dbo) · DB 간은 `db.schema.obj`(지금은 같은 DB 안 스키마만). PostgreSQL: `current_schema()` +
`search_path`(지금은 첫 스키마만 · 후속) · `public`. MySQL: 스키마 = 데이터베이스. SQLite: `main`.

**칸 선택** — `explorer.share_catalog`가 꺼져 있으면(기본 · 사용자 "연결별 칸") 계정마다 탐색기 칸·메타가 따로다. 그 연결의 트리를 아직 안 펼쳐 메타가 비었으면 링크·완성·상세는 **같은 카탈로그에서 메타를 가진 칸**을 본다(`ExplorerSet::meta_pane` · 수집 계정 = 그 칸의 계정 · 09-30 진단 = EDU01 칸 `schemas=0`이 원인).

**한계·후속(T-264)** — 한 서버 칸의 메타 세션은 **첫 연결 계정**으로 수집한다. 둘째 계정(예 EDU01)의 자기 스키마는 규칙 ①로 보이지만, 둘째 계정이
권한을 가진 **다른** 스키마는 수집 계정이 달라 미확인으로 남는다(보수적 = 허용처럼 보이지 않음). 연결별 수집 계정 태그(버킷마다 `collected_by`) +
세션 계정으로 재수집이 다음 단계.

> **12-29 수집 계정의 정의(T-264 S1 · D-612 ③)**: 규칙 ③의 "수집 계정"(`ExplorerSet::meta_account`)은 칸 열쇠(처음 만든 연결)의 계정이 아니라 **그 저장소를 실제로 읽은 계정**(`Explorer::collector`)이다 — 한 계정만 읽었으면 그 계정 · **자격 재결합**([54 §10-3](54-connection-model-and-disconnect.md))으로 둘 이상이 읽어 넣었으면 **없음**(다른 스키마 객체는 누구에게도 "확인됨"이 아니다 = 규칙 ① 현재 스키마 · ② PUBLIC 만 남는다) · 새 접속(오프라인 칸에 다른 계정이 붙는 경우 포함)은 처음부터 다시 읽으므로 그 계정 하나. 종전에는 재결합 뒤에도 칸 열쇠의 계정으로 남아, 그 계정이 돌아오면 다른 계정이 읽은 객체가 자기 것으로 판정됐다(허용처럼 보임 = 원칙 위반). 재결합이 실패하면(`Opened` 실패) 그 표식을 남기지 않는다. 시험 `meta_account_follows_the_account_that_actually_read` · `failed_rebind_does_not_leave_its_mark`. 남음 = S2(완성의 현재 스키마) · S3~S7(사용자 결정 넷 대기 · TODO T-264).

> **12-29 완성의 기준 스키마(T-264 S2)**: 접두 없는 자리의 완성 후보 · 이름 풀이의 기준 스키마도 링크와 같은 값 = **탭 세션의 현재 스키마**(서버가 답한 것 → 접속 `?schema=` → 계정 · `objlink_cur_schema` · 저장소의 스키마 목록에 있을 때만) — `intel::MetaView.cur`(`m.cur()`) · 모르면 종전대로 메타 세션의 현재 스키마(`snap.current_schema`). 종전에는 완성만 메타 세션(= 첫 연결 계정)의 스키마를 써서, 같은 서버에 둘째 계정으로 붙은 탭에서 접두 없는 표 후보가 첫 계정의 스키마에서 나왔다. 계정 하나만 쓰는 보통 경우는 두 값이 같아 달라지지 않는다(실서버 회귀 = V1 `intel-live-schema` · Oracle · SQL Server). 시험 `unqualified_tables_come_from_the_session_schema`.

> **12-29 완성의 객체 판정(T-264 S5 · S7 · D-612 ④)**: 완성 후보도 "허용되는 것처럼 보이지 않게" — 그 탭이 보는 메타를 **그 탭의 계정(+ 역할) 혼자 읽은 것이 아니면**(`ExplorerSet::meta_same_reader` · `Explorer::sole_reader_is` = 칸 공유 · 같은 카탈로그의 다른 계정 칸 폴백 · 자격 재결합 뒤) 현재 스키마 · PUBLIC · 사전 밖의 객체 후보를 **기본으로 뺀다**(`intel.unverified_objects` = hide) · dim = 같은 일치 등급의 맨 아래에 "unverified" 표시(오른쪽 설명 칸)와 함께 보인다 · 자기가 읽은 메타(보통 경우)는 그대로. 판정 단위 = **스키마**(객체별 · 버킷별 읽은 계정은 S3 · 남은 일). 실서버(Oracle 두 계정 · 칸 공유 · V1 `intel-two-accounts`): 다른 계정 스키마의 표 = hide 에서 후보 0 · dim 에서 "table · unverified" ✓ · 둘째 계정 탭의 접두 없는 자리에 자기 스키마의 표도 나온다(S2) — 단 메타 세션이 하나라 **사전(dictionary) 요청이 끝난 뒤**에야 그 스키마 버킷이 읽힌다(이 서버 실측 46초 · 그동안 후보는 사전 뷰뿐 · journal 12-29 §26 · §25 의 "미충족"은 22초만 본 오판).

> **10-08 한정 이름 미확인 링크(bin85 · 97ae995 → bb81c51 엄격 재확정)**: 스키마를 적은 이름(`APPDB.SP_X`)이 그 스키마에서 안 풀려도 링크는 만든다 = **미확인**(벽돌색 밑줄 · DDL 머리·호출 꼴 포함) · ~~툴팁 "(APPDB에 없음 · APPDB_SB에 있음)" + 우클릭 "다른 스키마의 같은 이름 ▸"~~ → **삭제(사용자 10-08 3차 "해당 DB에 있는지만 · 인접 검사 없음")** = 툴팁·카드 없음 · 스키마를 적은 이름은 후보 메뉴 없음(§10).

> **10-05 후보 메뉴(T-180 ⑦)**: 위 엄격 판정은 그대로다 — 스키마 없이 쓴 이름이 현재 스키마(세션 기준)에서 안 풀리면 **미확인**이고 다른 스키마로 자동 폴백하지 않는다(사용자 09-30). 대신 그 이름이 **다른 접속 스키마**에 있으면(`Snapshot::lookup_any_schema` · 종류 무관) 우클릭 메뉴에 하위 메뉴 **"다른 스키마의 같은 이름 ▸ `SCHEMA.NAME [Kind]`"**(최대 12)를 붙여 사용자가 고르게 하고, 고르면 객체 탐색기에서 그 객체를 찾아 선택한다(`objlink_candidates` · `reveal_obj_id` · 항목 id `objlink.cand:<id>`). **F4**(`obj.reveal`)도 캐럿 아래 링크가 못 풀리면 같은 메뉴를 캐럿 아래에 연다. 고른 것은 그 자리에서만 쓰이고 판정 규칙·링크 색은 바뀌지 않는다.

## 7. 우클릭 ▸ 객체 탐색기에서 보기(10-01 ㉗)

| 조각 | 자리 | 요지 |
|---|---|---|
| 메뉴 | `objlink_click`(우 · **`ctrl.right_click` = link_menu일 때만** · 기본 editor = Ctrl+우클릭은 편집기 메뉴 · D-312/D-313) | 설명 복사 · 이름 - 설명 복사 · ─ · **객체 탐색기에서 보기** = `objlink_reveal_target(k).is_some()`일 때만 활성(미확인 = 흐림) |
| 대상 | `objlink_reveal_target` → `explorer::RevealTarget{db, schema, kind, name, member}` | 판정과 같은 해석(`objlink_resolve`) · 컬럼 = 테이블 + 멤버 · `pkg.proc` = 패키지 + 멤버 · SQL Server `DB.스키마` 열쇠 → db |
| 찾기 | `Explorer::reveal` → `step_reveal`(단계 기계 · `drain` 끝마다) | 루트가 아직 안 읽혔으면 루트부터(㉗-c) · 앵커(스키마/SSMS DB) → 종류 폴더(묶음 로컬 펼침) → 객체 → 멤버 하위 폴더(Columns/Procedures/Functions) → 선택(조상 펼침 · 보이게) · 못 찾음 = 상태줄 |
| 실패 | `reveal_fail(t, 단계)` → 상태줄 `찾지 못함: 이름 (단계)` | 단계 = 루트 읽기 실패 · 스키마/DB 노드 없음 · 스키마 노드 읽기 오류 · 종류 폴더 없음 · 폴더 읽기 오류 · 폴더 목록에 없음 · 하위 폴더 없음 · 멤버 폴더 없음 · 멤버 없음(㉗-d) |
| 메뉴 | 열려 있는 동안 재분석을 미루고(㉗-k) · 재분석 때 `menu_link`를 구간으로 이어받으며(㉗-k) · Ctrl을 떼도 링크를 비우지 않는다(㉗-e) · 열기 `objlink_open_menu(k,p)` · 확정 `objlink_menu_pick(id)` 한 함수 | **첫 시도 실패의 진짜 원인**(journal §36) = 컬럼 선적재 응답 → 재분석 → `menu_link: None` |
| 추종 | 탭의 연결이 바뀌면 `ExplorerSet::focus_server`(㉗-j · 세션마다 한 번) = 그 칸 현재 스키마 행으로 | 두 칸이 세로로 이어져 보이지 않던 것 · **10-08 보완(7c28f4e)**: 그 서버 칸이 **이미 화면에 보이면 이동 없음**(`ExplorerSet::is_shown`) — 소스 열기 뒤 선택이 현재 스키마 행으로 튀던 결함 |
| 진단 | 찾기 중 로그 창 `[reveal] …`(단계·노드 상태 · `ExplorerAction::Log` · ㉗-f) · 펼쳐졌는데 자식 없음·Idle = 다시 읽기 · 메뉴 열 때 `[objlink] menu … reveal= own_meta= used_pane=`(㉗-g) | 재현 안 되는 "첫 번째 실패" 보고용 |
| 칸 메타 | 분석 전 `ExplorerSet::ensure_meta(spec)` = 자기 칸 메타가 비면 루트 읽기 시작(`kick_meta_load`) — 다른 칸 스냅숏(선적재 전엔 이 스키마 이름 없음)에 기대 메뉴가 흐리던 ㉗-g | journal §34 |
| 동시성 | 요청 한 칸(`reveal: Option`) = 최신 우선 교체 · 읽기는 기존 메타 스레드 · UI는 응답마다 한 단계 | 사용자 제안(싱글 큐 · 별도 스레드)과 대조 = [journal §32](journal/2026-09-30.md) |
| 세트 | `ExplorerSet::reveal`(칸 전환) · `after_reveal`(**어느 칸이든** `reveal_done` 소비 → 선택 행을 보이는 영역 1/3 지점에 · `drain`의 앵커 보정 **뒤**) | 탐색기 숨김이면 `view.explorer` 켬 · 포커스 = 탐색기 · 같은 서버 다른 계정 = 다른 칸(㉗-b) |
| 시험 | `objlink.reveal:<이름>` · `explorer.selpath:<파일>` · `scripts/win-objlink-reveal-e2e.sh` 4 | 명령은 `primary`(Ctrl)를 잠시 켜 분석 |

- **10-05 F4 · 팔레트 `obj.reveal`**(T-180 ③④ 첫 조각): 마우스 없이 **캐럿 아래** 객체를 같은 판정·같은 길로 찾는다 — `objlink_reveal_at_caret` → `objlink_reveal_target` → `objlink_reveal` · 키맵 명령 `obj.reveal` = F4 · 팔레트 "객체 탐색기에서 보기" · 못 풀면 상태줄 "캐럿 위치에 객체 탐색기에서 찾을 객체가 없습니다". 우클릭 메뉴의 id는 그대로 `objlink.reveal`. `obj.*` = 77 §1-1 액션 레지스트리의 첫 id. 격리 자체 시험(SQLite) = 테이블 → `… / Tables (2) / emp` · 컬럼 → `… / emp / Columns (3) / name` · 키워드 위 = 선택 없음 + 안내(journal 10-05 §11).

- **10-05 결과 그리드 열 머리 ▸ 객체 탐색기에서 보기**(T-180 ⑤): 열 머리 우클릭 메뉴 맨 아래 항목(id `obj.reveal`) — 출처 테이블 + 그 열 → 탐색기에서 `테이블 / Columns / 열` 선택(`reveal_table_member` · 해석은 링크·F4와 같은 길). **활성 조건 = 출처 문장이 단일 테이블 SELECT일 때만**(`Grid::reveal_table()` = 그리드 편집 판정과 같은 `gridedit_sql::analyze`) — 조인·쉼표 조인은 물론 **GROUP BY · DISTINCT · 식 열 결과도 흐림**(단일 테이블이어도 · 의도한 보수적 판정 — 틀린 대상으로 가느니 안 간다). 처음 구현은 SQL 복사용 추정값 `source_table`(`nsql_io::guess_table` = 조인이어도 첫 FROM 테이블)을 그대로 써서 `SELECT d.name FROM emp e JOIN dept d …`의 `name`이 `emp.name`으로 풀렸다 → 자체 시험의 조인 사례가 잡아 같은 날 고침(journal 10-05 §12).

- **10-05 Ctrl+좌클릭 동작 `objlink.click`**(T-180 ②): `objlink_click`의 좌클릭 분기 = 순수 판정 `click_action(설정값, can_reveal)` → `Reveal`/`Copy`(MC/DC 시험) — `reveal`이고 `objlink_reveal_target`이 풀릴 때만 탐색기로 · 아니면 복사. 좌클릭 길은 Ctrl을 누른 상태가 있어야 해서 기동 명령으로는 못 탄다(사용자 실기 U-183 · 기본값 `copy`의 복사는 클립보드를 건드려 자동 시험에 넣지 않는다).

- **10-05 참조 행 보기(FK 따라가기 · T-180 ⑥)**: 단일 테이블 결과(`Grid::reveal_table()`)의 셀 우클릭 메뉴 "참조 행 보기"(id `obj.follow_fk` · 외래 키 열이고 값이 있을 때만 활성) → `follow_fk(row, col)` = 그 행의 FK 열 값으로 부모 테이블을 **기본 키**로 조회(`SELECT * FROM 부모 WHERE pk = 값 [AND …]` · 복합 키 = 부모 PK 순서 · 리터럴은 `to_sql_literal`) → 문지기 → **새 결과 탭**. 제약은 결과 도착·메타 도착 때 `grid_fk_sync`가 1회 요청해 상세 캐시(`table_keys` · `DetailState`). 못 할 때 상태줄 = "외래 키를 따라갈 수 없습니다 — 테이블 제약을 읽는 중 / 키 값이 NULL / 참조 테이블에 맞는 기본 키가 없음". 설정 `grid.fk_follow`(on · 끄면 요청도 않음). 격리 자체 시험(SQLite · journal 10-05 §19) = 긍정 1(새 탭 `결과2` 1행 `10|dev`) · 부정 3(NULL 키 · FK 아닌 열 · 조인 = 새 탭 없음 + 상태줄) · 메뉴 캡처 3.

- **10-05 머무름 툴팁(T-179 ③ 첫 걸음)**: Ctrl 없이 포인터가 이름 위에 `objlink.hover_ms`(700) 머물면 설명 툴팁(Ctrl 툴팁과 같은 글 · 같은 자리 규칙 `objlink.tooltip_pos`) — 밑줄 없음 · 클릭 = 보통 캐럿 이동 · 이탈·키·클릭·휠 = 내림 · 팝업·메뉴·완성 열림 = 안 뜸. 분석은 Ctrl 링크 분석 그대로(`objlinks.hover` 모드 · `objlink_sync` want 조건) · 타이머 = 사건 루프 틱(`objlink_rest` → `objlink_hover_tick` · `hover_due`가 None이면 안 깨움). 격리 자체 시험 = 기동 명령 `ui.move`(앱 안 마우스 사건 · OS 주입 아님)로 `emp` 위 → 1.5 s 뒤 툴팁 "테이블 emp (설명 없음)" · 벗어남 → 사라짐 · 키워드(`SELECT`) 위 → 안 뜸 · 툴팁이 뜬 채 유휴 10 s CPU 0~31 ms(빈 자리와 같음).
- **10-06 hover 카드 동작 버튼(T-179 완료)**: 머무름 툴팁이 카드로 — 글 + 버튼 셋(`obj.reveal` 탐색기에서 보기 · `obj.rows` 데이터 200행 보기(테이블·뷰만 활성) · 설명 복사) · 설정 `objlink.card_buttons`. 🔧 첫 판의 결함 = 카드 버튼을 눌러도 아래 편집기로 감(캐럿 이동 · 카드만 닫힘) — `route_dispatch`(app/input.rs)가 MouseDown마다 `objlink_hover_end()`를 먼저 불러 `objlinks.active`가 꺼진 뒤 `objlink_click`에 못 닿음 → 카드 사각형 안 좌클릭은 hover를 걷지 않음 + 버튼 실행 뒤 카드 닫음(app/objlink.rs). 발견 = 협업 세션 격리 자체 시험(`ui.move` 머무름 → 버튼 위 `ui.click` → `result.dump` 새 탭 없음 · journal 10-06 §3). 실기 = U-194. · **10-08 [설명 복사] Shift+좌클릭 = `이름 - 설명` 복사**(우클릭 메뉴 "이름 - 설명 복사"와 같음 · 4a68d4c)
- **10-06 카드·툴팁 배치 규칙(T-179 2차)**: 기준 = **링크 글자 사각형**(줄 `[top, top+line_h]` · `TextBox::point_at`의 y는 줄 바닥이라 쓰지 않음) · 위치 = 61 §2-2대로 **정방향(`objlink.tooltip_pos`) → 반대쪽**(정방향이 편집기 영역 밖이면 · `flip_vertical` · 판정 host = 편집기 사각형) **→ 밀어 넣기**(창 전체 · `nudge_into`) · 링크 줄과 그 옆 글자를 덮지 않는다 · **카드 영역** = 카드 ∪ 링크 글자 둘레 + 8 px(`card_zone_contains`) — 포인터가 이 안에 있는 동안 카드 유지(틈·비스듬한 경로) · 벗어나면 닫힘. Ctrl 툴팁(`paint_tip`)·시그니처 카드(`sig_card_tip`)도 같은 규칙. 시험 = journal 10-06 §3-1(A 5행 · B 1행 뒤집힘 · C 시그니처 카드).
- **10-06 카드 버튼 = MouseUp 확정**(사용자 추가 요구 · 값 목록 팝업 버튼과 같은 규칙): 버튼 위에서 누르고 **뗄 때** 실행 · 누른 채 버튼 밖으로 벗어나 떼면 취소 · 기동 명령 `ui.click`(Down+Up) 회귀 = "데이터 200행 보기" → 결과2 rows=4(journal 10-06 §9 ⑤).
- **10-08 없는 객체 = 카드 없음**(98504fc · bb81c51 · 사용자 캡처): 미확인 이름 = 벽돌색 밑줄만 · Ctrl 툴팁·hover 카드를 띄우지 않는다(종전 "(현재 연결에 없는 객체)" 카드) · ~~다른 스키마에 있으면 안내 카드 유지~~ → bb81c51에서 그 안내도 삭제(`ObjLinkElsewhere` 제거 · §10 엄격 판정).
- **10-21 선적재 판정 = 테이블 코멘트를 아는가**(134차 win · 사용자 "탐색기 상세엔 설명이 있는데 hover 카드엔 (설명 없음)" · APPDB `DME_T100010`): `objlink_prefetch`가 상세(L3)를 청하는 조건 = 상세 `Unknown` **그리고** 테이블·루틴 링크면 `!Snapshot::comment_known(names, id)`(테이블 코멘트 값 또는 지도 항목 = NULL도 앎) · 컬럼·제약 링크면 종전대로 `!col_comments.contains_key(id)` — 종전 = 종류 무관 "컬럼 코멘트가 있으면 안 청함" → 스키마 워머(L2)가 컬럼 코멘트만 채운 테이블은 테이블 설명을 영영 못 받았다 · 함께 = 상세 패널의 테이블 단위 코멘트가 메타에도 들어가 카드가 같은 원천을 본다(`MetaStore::set_object_comments` · 85 §3).

- **10-05 `obj.*` 액션(얇은 판 · T-180 ④)**: 77 §1-1 액션 레지스트리를 "id 이관" 대신 **얇게** — 탐색기 우클릭 메뉴의 id 12개(`select` · `source` · `copy` …)는 E2E가 쓰므로 그대로 두고, 호스트 명령 `obj.*`가 **선택 노드에 대해 같은 길(`Explorer::menu_pick`)** 을 부른다(`act_selected` · `open_menu_selected` · `app/meta.rs` `obj_act`). 명령 = `obj.menu`(Shift+F10 · 선택 행 자리에 우클릭 메뉴) · `obj.select_rows` · `obj.source` · `obj.copy_name` · `obj.refresh` · `obj.refresh_meta` · `obj.sizes`(팔레트 "오브젝트 탐색기" 묶음) · 기존 `obj.reveal`(F4) · `obj.info`(Shift+F4) · `obj.rows`. 탐색기가 닫혀 있으면 열고 · 선택 없음 = 상태줄 "객체 탐색기에서 선택한 항목이 없습니다" · 삭제·서버 해제·접속처럼 **묻는 동작은 명령으로 두지 않는다**(메뉴에서만). `ObjectRef` 통일(링크 `Link` · 탐색기 `ObjectInfo` · `RevealTarget`)은 설계 메모로 남김(보류 가능).

## 8. 시스템 객체(10-01 ㉙)

- 메타(탐색기 스냅숏)에 없는 이름은 `builtin_class(dialect, schema, name)`(순수)로 한 번 더 — 시스템 패키지(`builtins::package`) = Package · 사전 객체(`builtins::system_objects`) = Relation · 접두는 `SYS`/`PUBLIC`/`SYSTEM`만. `SnapResolver::object_class`의 폴백.
- 툴팁: 시스템 패키지 멤버 = `builtins::signature`(예 `DBMS_XPLAN.DISPLAY_CURSOR(sql_id => NULL, …)`) · 사전 객체 = "(설명 없음)". "탐색기에서 보기"는 흐림(탐색기에 없다).
- 표에 없는 SYS 패키지(12-29 · T-257): 접속 뒤 사전 버킷을 읽을 때 SYS 패키지 이름도 함께 읽어(`nsql_catalog::dictionary` · 같은 요청의 질의 하나 · `ALL_OBJECTS` = 접근 가능한 것만 · 상한 5,000 · 실패 = 0개) 가짜 스키마 `$dict`의 **Package 버킷**에 올린다 → `SnapResolver::dict_package`가 정적 표보다 먼저 본다(접두 규칙은 같다). 완성 후보는 View 버킷만 읽으므로 섞이지 않는다. 버킷을 읽기 전 · 오프라인 = 정적 표(22개). 표 밖 패키지의 멤버는 시그니처가 없다(설명 없음).
- 시험: `objlink.dump:<파일>` · E2E ⑤.

## 9. "탐색기에서 보기" 조합 매트릭스(10-01 ㉗-i · `scripts/win-reveal-matrix-e2e.sh` · MC/DC)

저장된 암호 프로필(Oracle APPDB·APPDB_SB·EDU01 = 같은 서버 다른 계정 · DEMODB_19c = 다른 서버 PRD(`-R`) · SQL Server PLANDB · PostgreSQL Repository) · 케이스마다 새 프로세스(= 첫 시도) · 판정 셋 = ① 메뉴 판정 `reveal=true` ② 선택 경로 ③ `visible=true`.

| 조건 | 값 | 독립 변화 쌍(다른 조건 고정) |
|---|---|---|
| C1 연결 수 | 1 / 2 / 3 | A1 ↔ B1 ↔ D1 |
| C2 둘째 연결 | 같은 서버 다른 계정 / 다른 서버(방언 섞임) | B1 ↔ C2·C3 |
| C3 탭이 묶인 연결 | 마지막 연결 / 되돌아온 연결(A→B→A) | B1 ↔ B2 · C3 ↔ C4 · D1 ↔ D2 |
| C4 스키마/DB 전환 | 0 / 1 / 3(되돌림 포함) | A1 ↔ E1 ↔ E2 · A9 ↔ E4 ↔ E5·E6 |
| C5 객체 종류 | 테이블 / 소문자 테이블 / 프로시저 / 패키지 멤버 / 컬럼 / PG 테이블·함수 / SQL Server 테이블 | A1 ↔ A2 ↔ A4 ↔ A5 ↔ A6 ↔ A7·A8 ↔ A9 |
| C6 폴더 선확장 | 아니오 / 예 | A1 ↔ A3 |
| C7 조합+전환 | 둘째 연결 + 스키마 전환 | F1 |

케이스: A1~A9(단일) · B1~B4(같은 서버 둘) · C1~C5(다른 서버 둘 · C5 = `-R`) · D1~D3(셋) · E1~E6(전환) · F1. 결과·결함 = [journal §35](journal/2026-09-30.md).

## 10. DDL·시스템 프로시저 인자 객체 인식(T-315 · 10-08 · bb81c51 · 89be477)

사용자 10-08 예문(Oracle `ALTER TABLE … ADD (…)`·`COMMENT ON COLUMN`·제약 / SQL Server 괄호 없는 `ADD`·DEFAULT 제약·`sys.sp_addextendedproperty`)에서 링크가 안 되던 자리를 채운다. 판정은 `objlink::scan` 한 곳 · 시험 = `ddl_alter_comment_constraints_and_extended_properties`.

| 자리 | 예 | 링크 |
|---|---|---|
| `ALTER TABLE t ADD (…)` · `MODIFY (…)` 괄호 안 | `ALTER TABLE TB_ORDER ADD (NEW_A VARCHAR2(10), ORD_NO VARCHAR2(5) DEFAULT 'P');` | 컬럼(주인 = t · 메타에 없는 새 컬럼 = 미확인) |
| SQL Server 괄호 없는 `ADD` 목록 | `ALTER TABLE dbo.TB_ORDER ADD USE_YN CHAR(1) NOT NULL CONSTRAINT DF_USE DEFAULT ('Y'), REG_DTTM DATETIME2(0) NULL …` | 깊이 1의 `,` 다음 낱말도 컬럼 |
| `COMMENT ON COLUMN t.c` · `s.t.c`(PG 포함) | `COMMENT ON COLUMN S1.TB_ORDER.ITEM_CD IS 'y';` | 컬럼(스키마 = S1) |
| `PRIMARY KEY (…)` · `UNIQUE (…)` | `ALTER TABLE TB_ORDER ADD CONSTRAINT PK_TB_ORDER PRIMARY KEY (ORD_NO);` | 괄호 안 = 컬럼(CREATE TABLE 괄호뿐 아니라 ALTER에서도) |
| ★ 제약 이름 `LinkKind::Constraint` | `ADD CONSTRAINT PK_…` · `DROP CONSTRAINT PK_…` · 컬럼 `CONSTRAINT DF_USE DEFAULT …` · CREATE TABLE 괄호 안 제약 | 주인 = DDL 테이블 · 판정 `Resolver::has_constraint` = 메타 상세 키 목록(모르면 `None` = 정상 표시 후 요청) · 설명 = PK/UK/FK/CHECK + 컬럼 + 참조 · 탐색기 찾기 = 테이블 › Constraints/Keys/Foreign Keys/Indexes 멤버 |
| ★ `sys.sp_add/update/dropextendedproperty` 인자 문자열 | `@level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', @level1name = N'TB_ORDER', @level2type = N'COLUMN', @level2name = N'ORD_NO'` | 따옴표 속 이름 = 스키마/테이블·루틴/컬럼·제약(level 종류대로) · 프로시저 이름 = 루틴(시스템 객체) · `@name` 같은 인자 이름은 링크 아님 |
| 탭 메뉴 "객체 탐색기에서 보기" | 첫 문장이 `ALTER TABLE t ADD/DROP CONSTRAINT c` | `ddl_target.member` → 테이블 › 그 제약까지 선택 |

사용자 붙임 예문 원문(10-08 · 실기 기준):

```sql
-- Oracle
ALTER TABLE DMS_T100050 ADD (
	PLAN_VER_ID	VARCHAR2(20)
,	STEP_STA_CD	VARCHAR2(10)	DEFAULT 'P00'
);
COMMENT ON COLUMN DMS_T100050.PLAN_VER_ID  IS 'MP 버전 아이디';
COMMENT ON COLUMN DMS_T100050.STEP_STA_CD IS 'FP 진행상태코드(FP_STEP_STA_CD)';

-- SQL Server ①
ALTER TABLE dbo.SALES_ORDER ADD ORDER_STATUS VARCHAR(10) NULL;
ALTER TABLE dbo.SALES_ORDER ADD USE_YN CHAR(1) NOT NULL CONSTRAINT DF_SALES_ORDER_USE_YN DEFAULT ('Y');
ALTER TABLE dbo.SALES_ORDER ADD REG_USER VARCHAR(20) NULL, REG_DTTM DATETIME2(0) NULL CONSTRAINT DF_SALES_ORDER_REG_DTTM DEFAULT (SYSDATETIME());

-- SQL Server ②
EXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = N'주문 상태 코드', @level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', @level1name = N'SALES_ORDER', @level2type = N'COLUMN', @level2name = N'ORDER_STATUS';
-- sys.sp_updateextendedproperty = 같은 인자 · sys.sp_dropextendedproperty = @name + @level0~2
```

- **스키마 없이 쓴 이름**의 "다른 스키마의 같은 이름 ▸" 후보 메뉴(§6 10-05 · U-191)는 엄격 판정과 별개로 그대로 · 제약·컬럼 링크는 후보에서 제외(개발 세션 확인 10-08).
- **문법 보강**(82 §9): ansi `[clause ALTER TABLE]` · DROP objects에 function · Oracle ALTER 종류·`ALTER TABLE` MODIFY/ADD( · mssql ALTER COLUMN · pg ADD/ALTER COLUMN.
- ★ **엄격 판정 = 적힌(또는 현재) 스키마에서만 · 폴백 없음**(사용자 10-08 3차 "해당 DB에 있는지만 · 인접 검사 없음"): 미확인 링크 = 툴팁·카드 없음(다른 스키마 안내 삭제) · 스키마를 적은 이름 = 후보 메뉴 없음 · 탭 메뉴 = 적힌/현재 스키마에서 **종류까지** 맞을 때만(10-08 bin85의 같은 종류 다른 스키마 폴백 제거). 스키마 없이 쓴 이름의 "다른 스키마의 같은 이름 ▸" 후보 메뉴(§6 10-05)는 그대로.
- **괄호 없는 호출 `EXEC proc @a = 1`**(7c28f4e): 프로시저 이름 = 루틴 링크(메타에 없으면 미확인) · 시험 포함.
- 🔧 **카드 가는 길의 다른 줄 링크**(89be477 · 사용자 10-08 `PLAN_VER_ID`): 카드 영역 안에서 다른 링크를 지나면 카드가 교체·소멸하던 결함 → 교체는 앵커와 **같은 줄 띠**에서만(`switch_allowed_in_zone` · 이웃 단어 교체는 유지).
- ★ **카드 영역 안 다른 줄 링크 = 머무름 교체**(사용자 10-21 · 134차 · 결함 = 위로 뜬 카드가 바로 윗줄을 덮은 채 그 아래 깔린 링크로 옮겨도 카드가 안 바뀜): 같은 줄 띠 즉시 교체는 그대로 · **다른 줄 링크 위에 `objlink.hover_ms`(700 ms) 머무르면 그 링크로 교체** · 카드 **버튼 위 = 2배 머무름**(1.4 s · 위로 뜬 카드의 버튼 줄은 늘 바로 윗줄을 덮으므로 제외하지 않음) · 같은 링크 예약 중에도 포인터가 **버튼 위로 들어오면 마감 = 지금 + 2배로 연장**(버튼에 닿기 전 지나간 점의 700 ms 예약이 누르려는 사이 카드를 바꾸지 않게 · 8차) · 순수 `zone_dwell_target` → `Option<(링크, 배수)>` · 예약 `ObjLinks.zone_switch`는 재분석에서도 **구간으로 이어받음**(1차 결함 = L2 컬럼 워머 응답마다 `objlink_sync`가 예약을 지워 700 ms에 못 닿음) · 진단 `NSQL_TRACE_OBJLINK` = `[objlink] zone dwell armed …`/`due …` · 협업 V1(격리 홈 APPDB · 빈 줄 5 + 6·7행) = 틈 자리·버튼 줄 아래 모두 교체 ✓(캡처 `target/v1-card/t1`·`t2`).
- 라벨 "실제 객체와 비교…" → "실제 객체와 비교"(b9f2d56).

## 5. 후속(T-257)

- 2차(09-29 · 사용자)에서 반영됨: 표시 방식 3택 · 정상/미확인 스타일 · 향상·큰 파일 모드에서 동작 유지(표시 none) · 부분 분석(보이는 줄만 — 아래 목록의 "보이는 줄만 스캔"은 큰 파일·상한 초과에 한해 끝남).

- 좌클릭 동작 교체(사용자 예고 · 예 = `obj.info` 객체 정보 탭 · 77 §1-3) · 메뉴에 `obj.copy_name/qualified`·`obj.data` 추가(✅ `obj.reveal` = §7 10-01) · 컬럼 타입·NULL·기본값을 툴팁 둘째 줄에 · 프로시저 시그니처 · 문장이 큰 파일일 때 **보이는 줄만** 스캔 · 향상 모드 밖에서도 `intel_unsuitable`과 같은 판정 공유.
