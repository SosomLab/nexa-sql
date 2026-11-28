# 22 · 드라이버 확장(GitHub 최신 다운로드 · SxS 다중 버전 · 관리 UI) · DBeaver식 접속 대화상자

> 사용자 요구(09-13, 순차):
> ① *"다양한 데이터베이스를 지원하려면 DBeaver 형태(접속 설정 대화상자)가 맞다. Golden 화면(로그인 리스트)은 1번."*
> ② *"DBeaver는 드라이버를 필요할 때 추가 Download한다. 우리도 GitHub에서 다운로드해서 확장 사용하는 방식으로."*
> ③ *"최신 버전이 다운로드되도록."*
> ④ *"DBMS 버전별로 Client/드라이버가 다른(하위 호환) 버전이 필요한 경우가 있는지 확인하고, 필요하면 SxS처럼 여러 버전을 로컬에 보관 · 사용자가 목록을 보고 삭제도 할 수 있게 설계."*
>
> 결정 = [10 DR-23·DR-24](10-decision-record.md). **이 문서는 설계다 — 구현은 §7 순서(백로그 T-27~T-31)로 착수한다.** 기존 자산: [09 §4-3](09-editor-and-packages.md)(stdio JSON-RPC 드라이버 플러그인) · [06 §A](06-rust-ecosystem.md)(드라이버 지형) · [21](21-connection-profiles.md)(프로필 저장소 — 드라이버 버전 고정 필드가 여기 붙는다) · nexa-dir `docs/17`(Ed25519 서명 검증).

---

## 1. 접속 대화상자 — DBeaver 형태 + Golden 로그인 리스트

사용자 스크린샷 3장에서 채택할 것과 버릴 것:

| 요소 | 출처 | 채택 |
|---|---|---|
| **좌측 트리**(Connection settings › General · Metadata · Errors and timeouts · Data Transfer / Data Editor / SQL Editor) | DBeaver | ✅ 골격 — 1차는 `Connection settings`(Main · Advanced · Driver properties 탭)만 채우고 나머지는 자리만 |
| **Main 탭**: Connect by `Host` / `URL` · Host · Port · Database(+ Oracle: Service Name/SID 선택 · TNS · Custom 탭) · Authentication(Username/password 콤보 → Username · Password · **Save password** 체크) · Role(Oracle: Normal/SYSDBA/SYSOPER) · Local Client(Oracle 클라이언트 선택 콤보) | DBeaver | ✅ 그대로. **Save password = [21] 봉투 저장 여부**. Local Client 콤보 = §4 SxS 버전 선택 |
| **Driver name: Oracle [Driver Settings] [Driver license]** 하단 줄 | DBeaver | ✅ `Driver Settings` → §5 드라이버 관리자 · 미설치면 버튼이 **"Download …"** 로 바뀐다(DBeaver의 "Download driver files" 대화상자 대응) |
| **Test Connection …** / OK / Close | DBeaver | ✅ `nsql conn test`와 같은 경로(워커에서 접속 후 끊기 · 경과 시간 표시) |
| **Login List**(이름 · Pin · Username · Database · 마지막 사용) + New/Edit/Delete/Filter/Import·Export | Golden | ✅ 대화상자 **왼쪽 또는 첫 화면**에 프로필 목록으로. 이름 = [21] 프로필 이름 · Pin = 정렬 고정 · 더블클릭 = 접속 |
| Read Only 체크 | Golden | ✅ 프로필 필드 `read_only`(세션 `SET TRANSACTION READ ONLY`/`ApplicationIntent=ReadOnly`) — 2차 |
| SSH · 프록시 탭 | DBeaver | 📐 `nsql-net` 터널(T-3) 이후 |

**프로필 모델 확장**([21] `ConnectSpec` + 파일 키): `driver=<id>@<version>`(§4 · 없으면 최신 설치본) · `save_password`(봉투 유무로 표현 — 별도 키 불요) · `read_only` · `pin` · `last_used`(선택 · 목록 정렬용). 파일 형식은 그대로 key=value이므로 구버전이 읽어도 깨지지 않는다(미지 키 보존 — nexa-conf 규약).

**구현 위치**: `crates/nexa-sql/dialog/connect.rs`(호스트) — nexa-ctl `Combo`·`TextBox`·`Checkbox`·`Tree`·`Button`으로 그린다(컨트롤 17종 안에 다 있음 · 새 컨트롤 불요). 지금 최소 창의 [이름 칸 · 접속 칸 · Save]는 이 대화상자가 들어오면 **접속 칸 = 현재 프로필 표시 + `…` 버튼**으로 축소된다.

### 1-1. 간략 접속 — 접속 문자열 한 줄로 바로 접속(사용자 10-22 · 135차 · T-389)

- 자리 = 접속 폼 **맨 위 줄** "접속 문자열(간략 접속)" 칸 + [바로 접속] 버튼(포트 칸과 같은 폭) · 칸 안 Enter = 같은 길 · 칸은 저장본·필수 판정 밖(`Field::Quick`).
- 동작 = 문자열을 풀어 폼을 채우고 **프로필을 자동 저장**한 뒤 접속 버튼과 같은 길로 접속한다. 이름 = `방언-호스트[-DB]`(이름 규칙 밖 글자는 `_` · 파일 방언(SQLite)은 파일 이름 · 같은 이름이 있으면 `-2`, `-3` …) · 순수 함수 `quick_profile_name`.
- ★ **비밀번호는 저장하지 않는다** — 문자열에 비밀번호가 있으면 이번 접속에만 쓰고 세션 자격 금고에 보관(`remember_pw` · 21 §7) · 프로필 파일에는 비밀번호 키가 없다. 문자열에 비밀번호가 없으면 필수 항목 경고와 함께 비밀번호 칸으로 포커스가 가서 직접 입력한다. 나중에 저장하려면 프로필을 고쳐 [저장] 체크로 적용한다.
- 저장 뒤 상태줄 = "프로필 저장: <이름> = … · 이제 접속 칸에 '<이름>'만 넣어도 됩니다" · 기동 명령 = `conn.quick:<접속 문자열>`(자체 시험) · 로그인 창 기본 높이 526 → **580**(`login.window_h` · 줄 하나 추가분).
- 확인(10-22 협업 V1 · 격리 홈 · MySQL) = 비밀번호 있는 문자열 → `mysql-127.0.0.1-nexa` 저장(PW 없음) + 접속 ✓ · 같은 문자열 두 번째 → `-2` · 비밀번호 없는 문자열 → 저장 + 비밀번호 칸 포커스 + "필수 항목: 비밀번호".

### 1-2. 프로필 변수 버튼 줄(10-27 · 141차 win · T-153 후속 2 · D-365)

- 자리 = 서버 유형 줄 아래 **전폭 버튼 [프로필 변수 (n)…]** 한 줄(라벨 없음 · 높이 26+8 · `Msg::BtnProfileVars` · n = 폼의 변수 개수) → 별도 창 "Nexa SQL - 프로필 변수 [<프로필>]"(변수 창과 같은 꼴 · [값 넣기] [삭제] [닫기] · Esc) · 프로필 변수 자체는 [21](21-connection-profiles.md) 프로필 변수 줄.
- 창은 **폼의 뷰** — 원천은 `ConnectPanel::vars` 하나 · 창의 변경은 폼에 즉시 반영(§9 바뀜) · 파일 쓰기는 폼 [저장]에서만.
- 로그인 창 기본 높이 580 → **614**(`login.window_h` · D-365) · 확인(협업 V1) = 바깥 높이 619 → 653(+34).

### 1-3. SSH 터널 줄(10-28 · 160차 win · T-3 2차 · D-389 · ★ 161차 = 기본 접힘 D-390)

- ★ **161차(D-390 · 사용자 "자주 안 쓰니 확장 버튼으로")** = 호스트 줄 아래 상시 줄을 없애고 **프로필 변수 버튼 줄을 반반** — 왼쪽 [프로필 변수 (n)…] · 오른쪽 **[SSH 터널…]**(값 있으면 "SSH 터널 (켬)…" · 펼친 상태 "SSH 터널 접기") · 펼치면 **그 줄 아래** SSH 터널(왼쪽) + SSH 키(오른쪽) 한 줄 · 접어도 값은 스펙·저장본에 그대로 · ssh 값 있는 프로필 불러오기 = 자동 펼침 · New = 접힘 · Tab = 펼침 때만 맨 끝.
- (160차 원안 = 호스트+포트 줄 바로 아래 상시 한 줄 · 반반 나눔 · 라벨 필수 점 없음(늘 선택) — 161차가 대체.)
- **파일 방언(SQLite·DuckDB·Access…)은 버튼·칸 모두 숨김**(프로필 변수 버튼 전폭 · Tab 순서 밖 · 빈자리 없음).
- 불러오기·저장·버리기·바뀜 표식(§9)은 다른 칸과 같은 길 · 저장 = `ConnectSpec.ssh`/`ssh_key`(빈 칸 = None · 양끝 공백 제거) → 볼트 `ssh=`/`ssh_key=` · 동작은 [21 §10](21-connection-profiles.md).
- 로그인 창 기본 높이 614 → **648**(`login.window_h` · D-389) · 확인(협업 V1) = 바깥 1056×687 · 161차 접힘에도 648 유지(펼친 상태 기준 · 접히면 상태줄 칸 +34 px).

## 0. 09-15 개정(DR-29) — 전송은 프로세스가 아니라 **in-process 동적 라이브러리**

> ✅ **구현됨(10-22 · 136차 · T-27 ①② · D-347 · 31cc01b)** = `nsql-abi`(ABI v1 함수 13 + 코덱) · `nsql-driver-dyn`(LoadLibraryW/dlopen 로더 · `DynSession`) · SQLite cdylib 참조 드라이버 · ✅ ③ 레지스트리(9646dcf) = `NSQL_DRIVER_DIR` > `<설정 폴더>/drivers` · `drivers/<id>/<ver>/nsql_driver_<id>.{dll,so,dylib}` · 최신 버전 선택 · 내장 없는 방언 = 확장 폴백(지연 로드) · 남음 = 로그인 콤보 확장 방언 표시 · `?driver=` 명시 · 커서·벌크·카탈로그 ABI · 매니페스트·다운로드(T-28·T-29).

### 0-1. ★ D-350 구현(10-23 · 사용자 "모든 드라이버 별도 설치형") — A ABI v2 · B 7종 cdylib

- 설치본 = 드라이버 없는 판(남는 것 = Oracle OCI만 · Instant Client 의존) · 나머지 = 확장(접속 시 자동 설치 = C단계 · 오프라인 번들 = `nsql-drivers-all-<ver>-<os>-<arch>.zip`) · 개발·시험 빌드 = feature로 내장 유지.
- **ABI v2**(42ac8e0) = `ABI_VERSION` 2 · v1 함수 13 + `call(op, 코덱 입력 → 코덱 출력)` + `set_message_sink(cb, ctx)` + `copy_out(sql, csv, write_cb, ctx, rows)` · 모르는 op = "unsupported"(함수표 배치 불변 · op 추가로 ABI 버전을 올리지 않음).
- **코덱 꼬리 필드(10-26 · 140차 mac · [journal 10-26 §5-1](journal/2026-10-26.md))** = 결과(`ExecResult`) 끝에 `pending`(u8 있음 + u32 커서 핸들) · `limits_hit`(u32 비트) — 종전엔 빠져 확장 드라이버는 서버 커서를 늘 잃었다(스크롤 끝마다 엄격 재질의 토스트) · 호환 규칙 = **끝에만 덧붙임** · 리더는 `Reader::at_end()`로 꼬리가 없으면 기본값(옛 드라이버 ≤ 0.1.6 = None · 빈 제약) · 옛 앱은 꼬리를 읽지 않고 무시 · **`ABI_VERSION`은 2 그대로**(적재는 버전 정확 일치 → 올리면 설치된 확장이 전부 거부됨).
- **코덱 꼬리 2 `timing`(10-28 · 150차 win · T-432)** = `limits_hit` 뒤에 `timing`(u32 개수 + 단계마다 stage u8(`STAGE_ORDER` 11) · ns u64 · rows u8+u64 · bytes u8+u64 · note opt_str) · 기능 비트 `CODEC_RESULT_TIMING = 2`(`CODEC_FEATURES_BITS = 3`) · 디코더는 모르는 단계를 건너뜀 · 왕복 시험 = 옛(꼬리 없음) · 꼬리 1만 · 미래 페이로드 · 종전엔 확장 드라이버의 단계 시간이 빈 `Timeline`으로 와서 러너가 전체를 `Execute`로 넣었다 · 새 판 게시 = 사용자 결정.
- ★ **규칙: 코덱에 새 결과 필드를 넣을 때는 반드시 꼬리에**(중간 삽입 = 옛 짝과 바이트가 어긋남) + `at_end` 가드 + 왕복 시험에 **"꼬리 없는 옛 페이로드"·"뒤에 모르는 바이트가 더 있는 미래 페이로드"** 케이스 · 확장 경로 실기(V1)는 lite 변형(`--no-default-features --features nexa-sql/driver-oracle-oci` · 별도 `--target-dir`) + `NSQL_DRIVER_DIR`로. 남은 미직렬화 = `timing`(T-432).
- ★ **`Caps.syntax`는 ABI로 보내지 않는다(10-30 · 180차 · T-149 ④ · D-402 대기)** — 방언의 문법 사실(드라이버가 덮을 일 없음)이라 nsql-abi Writer는 `syntax: _` 명시 생략 · Reader는 `Syntax::ansi()`로 자리 채움 · nsql-driver-dyn이 디코드 직후 `Caps::of(dialect).syntax`로 덮는다 → 코덱 바이트 불변 · 옛 드라이버 패키지(drivers-v0.1.9) 그대로 호환 · 시험 `caps_round_trip_all_dialects`가 규칙 단언.
- ★ **혼합 조합(새 앱 + 옛 드라이버) 규칙(10-26 · 2차 결함)** — 꼬리를 읽을 수 있어도 옛 드라이버는 `pending`을 보내지 않는다. 그런데 커서 지원(`cursor_supported`)을 그대로 믿으면 러너가 상한 +1을 하지 않아(`push_max_rows`) **200행에서 "더 없음"으로 조용히 잘린다** → 코덱 기능은 **op로 물어본다**(op 19 `CODEC_FEATURES` · 모르면 거짓 → 커서 미지원으로 = 상한 +1 · OFFSET/재질의 = 종전 설치본 동작). 새 코덱 기능도 같은 비트로 알린다.

| op | 이름 | 뜻 |
|---|---|---|
| 1 | CAPS | 능력표(`Caps` 필드 전부 · 열거형 u8 · 드라이버의 `&'static str`은 본체가 세션당 1회 leak) |
| 2 | DRIVER_NAME | 드라이버 표시 이름 |
| 3 · 4 | FETCH_CURSOR · FETCH_CURSOR_PAGE | 서버 커서(REF CURSOR) 받기 · 페이지 |
| 5 | CURSOR_SUPPORTED | 커서 유지 가능 여부 |
| 6 · 7 | FETCH_NEXT · CLOSE_CURSOR | 다음 페이지 · 커서 닫기 |
| 8 | SET_CALL_TIMEOUT | 호출 상한 |
| 9~15 | BULK_BEGIN · PUSH · FLUSH · COMMIT · ROLLBACK · FINISH · DROP | 대량 적재 싱크(세션당 1 · `Slot.bulk` · 본체 `DynBulkSink`) |
| 16 · 17 | CATALOG_TABLES · CATALOG_COLUMNS | 드라이버 카탈로그 훅(ODBC `SQLTables`/`SQLColumns` 등) |
| 18 | CANCEL_DROPS_SESSION | 취소가 **세션을 끊는** 방식인가(out u8 · `CancelHandle::drops_session` · SQL Server·Db2 = 소켓 종료 → 취소 뒤 재접속) · 옛 드라이버(모르는 op) = 거짓 — 138차(Db2 · CI 40157404807) · 10-27 표 보완 |
| 19 | CODEC_FEATURES | 코덱 기능 비트(out u32 · bit0 `CODEC_RESULT_TAIL` = 결과 꼬리 필드) · 본체 `DynSession.result_tail`(open 때 1회 · 모르는 op = 거짓) · 거짓이면 `cursor_supported()` 거짓(`cursor_ok` 순수 · MC/DC) — 10-26 140차 |

- **진입 심볼**(441e83a) = 드라이버별 **`nsql_driver_vtable_<id>`**(`#[export_name = concat!]`) — 하나의 공통 심볼이면 내장 빌드(rlib 여러 개 정적 링크)에서 LNK2005 · 로더 = `DynDriver::load(path, id)`.

| id | 크레이트 | 비고 |
|---|---|---|
| `sqlite` | nsql-driver-sqlite | |
| `pg` | nsql-driver-pg | |
| `mysql` | nsql-driver-mysql | MariaDB 포함 |
| `mssql` | nsql-driver-mssql | |
| `oracle-thin` | nsql-driver-oracle-thin | Instant Client 불필요 |
| `oracle-oci` | nsql-driver-oracle | cdylib 파일 이름 = `nsql_driver_oracle.{dll,so,dylib}` → 매니페스트 `lib`로 적음 · **설치본에 남는 유일한 드라이버**(Instant Client 의존) |
| `odbc` | nsql-driver-odbc | `#[cfg(windows)]`(D-345) |

- **허브 상태** = `driver_status(id)` = Builtin(이 빌드에 정적 링크) / Extension(드라이버 폴더에 설치됨) / Missing → `open()`은 후보 id를 차례로 시도하고 없으면 `ERR_DRIVER_MISSING`(-1350 · 메시지에 `nsql driver install <id>`) · 보조 = `DRIVER_IDS` · `ext_ids` · `dialect_of_ext` · `ext_crate_name` · `is_builtin`.
- ✅ **C 자동 설치**(e62752a) = 허브 `open_auto` = 오류 -1350 + 정책 → 첫 후보 id를 색인 → 다운로드 → 검증 → 설치 → 1회 재시도(실패 = 원래 오류 + "auto-install failed: …") · 설정 `driver.auto_install`(기본 켬) · GUI 진행 = 상태줄 + 접속 창 베일 · CLI 진행 = stderr `[driver] id: stage pct` · `available()` = 이 OS의 전 방언(콤보 꼬리 사라짐) · 오프라인 번들 = §5-1.
- ✅ **D 릴리스 워크플로**(b93ca33) = `.github/workflows/drivers.yml`(태그 `drivers-v<ver>` → 4 매트릭스 빌드 → 포장 → 서명·자가 검증 → 오프라인 번들 → **pre-release** → `drivers/index.json` 갱신 커밋 · 33 §5-5-1) · 설치본 = 드라이버 없는 판(`--no-default-features --features …/driver-oracle-oci` · 경량 CLI Debug 22.0 → 12.4 MB).
- ✅ 전 단계 완료(11-01 정합) = E 문서(T-396 · T-454) · C2 GUI [파일에서 설치…](`driver_win.rs` · `app/drivers.rs`) · 첫 릴리스 `drivers-v0.1.0` → 현행 **drivers-v0.1.9**(10-30) · 갱신 = D-423 · (이력) 남은 단계 = E 문서 · C2 · 첫 릴리스(시크릿 `NEXA_DRIVER_KEY_B64`·`NEXA_DRIVER_KEY_PASS` 등록 뒤).
- ⚠ **`oracle-thin` 확장의 알려진 결함(11-29 · T-531 · [journal 11-29 §9](journal/2026-11-29.md))** = drivers-v0.1.0 ~ v0.1.15(전부 `oracledb` =26.0.0-beta.4 · 실측 = 0.1.5)는 정수부가 00으로 끝나는 수(100 · 300 · 1000 …)를 정규형이 아닌 NUMBER로 바인드한다(키 조회 0행 · 저장 값이 `=` 비교에 안 잡힘). 소스의 우회 수정(끝이 00인 정수 = 글 바인드)은 **확장 새 판을 게시해야** 설치본에 닿는다(릴리스 = 사용자 결정 · 설치된 확장은 스스로 바뀌지 않음 · 갱신 = D-423) — 그때까지 피하는 길 = `oracle.driver=oci`. 새 판을 낼 때 릴리스 노트에 넣을 것 = 결함 범위 · 저장된 값의 찾기 `WHERE c <> c * 1` · 고치기 `SET c = c * 1`.


사용자 요구 *"로딩 시간·불필요한 메모리·속도 지연이 없는 구조"* · *"exe 분리가 아니라 동적 라이브러리/플러그인"*. 실측(release · 09-15): `nsql` 기동 ≈ 20ms(sqlite 실행 포함 24ms) · GUI 사설 메모리 8.5MB · 드라이버 전역 초기화 0(MSSQL tokio 런타임·Oracle ODPI-C는 **첫 접속 때** 만들어짐). 정적으로 링크된 드라이버는 OS 요구 페이징 덕에 **쓰지 않으면 RAM에 올라오지 않는다** → 내장 4종은 정적 유지가 최적(분리 = 비용만 추가).

| 방식 | 기동 | 메모리 | 호출 지연 | 격리 | 쓰임 |
|---|---|---|---|---|---|
| 정적 링크(현재) | 0 | 사용분만(페이징) | 0 | 없음 | 내장 Oracle·MSSQL·PG·SQLite |
| **cdylib(C ABI · dlopen 지연 로드)** | 첫 접속 시 ~1ms | 로드한 드라이버만 | 0(직접 호출) | 없음(패닉은 `catch_unwind`) | **확장 드라이버**(다운로드 · SxS · 무재설치 갱신) — §2의 "프로세스"를 이것으로 읽는다 |
| stdio JSON-RPC 프로세스 | 스폰 50~100ms | 별도 프로세스 | 왕복당 직렬화 | 완전 | 격리가 꼭 필요할 때만(같은 ABI를 프로세스 호스트가 감쌈 · 선택 모드) |

구현 순서(T-27 개정): `nsql-abi`(버전 있는 C vtable · `Value/ExecRequest/ExecResult` 바이너리 코덱 — RPC 프로세스에도 재사용) → 드라이버 크레이트 `crate-type = ["rlib","cdylib"]` + `export_driver!` → `nsql-drivers` 지연 로더(`<exe>/drivers/` · `NSQL_DRIVER_DIR` · 외부 crate 0: `LoadLibrary`/`dlopen` 직접 선언) → 다운로드·SxS(T-28·29)는 그대로.

## 2. 드라이버 = 확장 — GitHub Releases에서 내려받는 별도 프로세스(→ §0: 기본 전송은 in-process cdylib · 프로세스는 격리 선택 모드)

### 2-1. 왜 "다운로드"가 필요한가 (단일 바이너리 원칙 DR-1과의 조화)
- 본체는 **올 러스트 단일 바이너리**(DR-1). ★ **D-350(10-23)**: 설치본 내장 = **Oracle OCI만** · 나머지(SQLite · MSSQL · PG · MySQL · Oracle Thin · ODBC · DuckDB · ClickHouse · Db2)는 **확장 cdylib**(접속 시 자동 설치 · §0-1) · 개발 빌드(cargo 기본 feature)와 full 변형(D-352 선택)은 전부 내장. (이력: 09-13 원안 = 순수 Rust 드라이버 내장 · 다운로드 대상 아님)
- 다운로드가 필요한 것은 **본체에 넣을 수 없거나 넣기 싫은 것**: ⓐ 벤더 네이티브 클라이언트가 필요한 드라이버(Oracle ODPI-C + Instant Client · Tibero/Altibase/CUBRID ODBC) ⓑ 라이선스가 본체와 섞이면 안 되는 것(GPL · 벤더 EULA) ⓒ 크기가 큰 것 ⓓ 버전을 **여러 개 나란히** 두어야 하는 것(§4) ⓔ 서드파티가 만드는 드라이버(JDBC 래퍼 등).
- DBeaver는 Maven Central에서 jar를 받아 `%APPDATA%\DBeaverData\drivers\maven\`에 버전별로 둔다([참고](https://dbeaver.com/docs/dbeaver/Driver-Manager/)). 우리는 **GitHub Releases**가 그 자리다(사용자 지정).

### 2-2. 형태 = stdio JSON-RPC 프로세스 ([09 §4-3](09-editor-and-packages.md) 확정)

> 10-23 현재 = in-process cdylib(§0 · ABI v2 §0-1 · D-350)가 기본 형태 · 아래 프로세스 형태는 격리가 필요할 때의 선택지로 남는다.
```text
nexa-sql / nsql ──spawn──▶ drivers/<id>/<ver>/nsql-driver-<id>(.exe)   ← 확장 1개 = 실행 파일 1개(+ 동봉 라이브러리)
          ◀── stdin/stdout JSON-RPC 2.0 (길이 접두 프레임) ──▶
메서드 = nsql_core::Session 포트 1:1 — connect · execute · fetch_cursor · commit · rollback · set_option · cancel · describe(카탈로그)
값 인코딩 = nsql_core::Value(JSON · BLOB은 base64 · 대용량 결과는 fetch_cursor 페이징)
```
- (원안 09-13 · DR-29가 **C ABI cdylib**로 해소 · 지금은 격리가 필요할 때 프로세스를 고르는 근거로만) **왜 cdylib이 아닌가**: Rust ABI 불안정 · 크래시 격리 없음 · **한 프로세스에 Oracle 클라이언트 하나만**(§4-1) → 프로세스여야 SxS가 된다. 언어 무관(Java JDBC 래퍼도 확장이 된다). 라이선스 격리(GPL 드라이버도 본체 오염 없음).
- WASM(`wasmi` · DR-16)은 **소켓·네이티브 라이브러리 로드가 안 되므로 드라이버에는 부적합** — 코드 플러그인(TextCommand 등)에만 쓴다.
- 내장 드라이버와 확장 드라이버는 **같은 `Box<dyn Session>`** — `nsql-drivers` 레지스트리가 `Dialect`/`driver=` 값으로 내장 vs `nsql-driver-rpc`(프록시 세션)를 고른다. UI·CLI는 차이를 모른다(DR-7).
- **포트 계약 체크(새 드라이버·확장 드라이버 공통 · 10-11 추가)**: ⓐ **0건 결과도 컬럼 메타가 있는 빈 `ResultSet` 하나를 낸다**(43 §3-1 · SQL Server tiberius처럼 빈 집합 메타를 안 주는 라이브러리는 드라이버 안에서 보충 · journal 10-11 §4) ⓑ 페치는 배치 단위로 취소 깃발을 본다(43 §3-4) ⓒ `Caps`로 능력을 말한다(61 §1-6).

### 2-3. 배포 저장소·자산 이름·매니페스트

> ★ **드라이버 버전 = 자체 버전(10-23 · 4fd25c2)** = `nsql_abi::DRIVER_VERSION`(지금 `0.1.1`) · 앱 버전과 독립 · 내장 드라이버의 표시 버전도 이 값 · `package-drivers.py`가 `drivers-v<ver>` 태그와 대조(다르면 중단) → 드라이버 릴리스 전에 상수를 올린다.

> 10-23 1a9f02f = `DRIVER_VERSION` 0.1.1 → **0.1.2**(다음 `drivers-v0.1.2` = Linux/macOS ODBC 첫 공개 · 색인 이름 "ODBC" · "Oracle (Thin)").

> ★ 10-23 d0f311d = 자산 태그 접두 `TAG_PREFIX` 기본값 `drivers-v`(옛 `driver-<id>-v` 잔재 정리) · 설치 오류 = `InstallError { kind, item, detail }`(12종) → 호스트가 종류별 Msg.

> ★ **10-22 D-349로 바뀜** = 저장소 = **SosomLab/nexa-sql**(별도 드라이버 저장소 없음 · 서드파티는 색인 `repo` 필드로 다른 저장소) · 색인 = 저장소 안 **`drivers/index.json`**(raw URL `https://raw.githubusercontent.com/SosomLab/nexa-sql/main/drivers/index.json` · ETag · API 아님 · 앱 릴리스와 무관 · 갱신 = 커밋) · 자산 = 같은 저장소 Releases · 태그 **`driver-<id>-v<ver>`**(앱 태그 `v*`와 분리 · ★ 10-23 D-350 = 한 태그 `drivers-v<ver>`로 바뀜 · §3-1) · ★ 드라이버 릴리스 = **모두 pre-release**(앱 `releases/latest`를 가로채지 않게) · 아래 블록은 설계 당시(별도 저장소 안) 그대로 둔다(자산 이름 규칙·매니페스트 설계는 유효).

```text
저장소  github.com/SosomLab/nexa-sql-drivers            (드라이버 전용 · 태그 = <id>-v<semver> · 확장별 독립 릴리스)
       또는 확장별 저장소 nexa-sql-driver-<id>          (서드파티는 자기 저장소 — 색인이 URL을 가리킨다)
자산    nsql-driver-<id>-<ver>-<os>-<arch>.{zip|tar.zst}   os = windows|macos|linux · arch = x86_64|aarch64
        nsql-driver-<id>-<ver>-<os>-<arch>.sha256
        nsql-driver-<id>-<ver>-<os>-<arch>.sig             Ed25519(SosomLab 배포 키 · 본체에 공개키 내장 · nexa-dir 17 설계 재사용)
색인    github.com/SosomLab/nexa-sql-drivers/releases/latest 의 자산 `index.json`
        { "drivers": [ { "id": "oracle-oci", "name": "Oracle (OCI · Instant Client 동봉)", "dialect": "oracle",
                         "repo": "SosomLab/nexa-sql-drivers", "tag_prefix": "oracle-oci-v",
                         "requires": { "server": ">=11.2.0.4" }, "license": "…", "sxs": true }, … ] }
확장 안  nexa-driver.json  { "id", "version", "dialect", "protocol": 1, "exec": "nsql-driver-oracle-oci",
                            "client": { "kind": "oracle-instant-client", "version": "19.25" },
                            "compat": { "server_min": "11.2.0.4", "server_max": "21c" } }   ← §4 호환 표의 원천
```


#### 2-3-1. 구현된 매니페스트와 CLI(10-22 · T-28 1차 · 2ff65a8)

위 설계의 `nexa-driver.json` 가운데 **지금 읽는 필드**(그 밖 필드 `exec`·`client`·`compat`는 무시 · 다운로드·호환 표는 T-29 몫):

| 필드 | 뜻 | 필수 |
|---|---|---|
| `id` | 드라이버 id(폴더 이름 `<id>`와 같게) | ✅ |
| `version` | 판(폴더 이름 `<ver>` · 최신 선택 = 숫자 세그먼트 비교 · 프리릴리스 < 정식) | ✅ |
| `dialect` | 방언 이름(`oracle` · `mysql` · `odbc` …) | ✅ |
| `protocol` | ABI 버전(= `nsql_abi::ABI_VERSION` · 지금 1) · **호스트와 다르면 목록·최신 선택에서 제외** | ✅ |
| `lib` | 라이브러리 파일 이름 재지정(선택 · 없으면 `nsql_driver_<id>.{dll,so,dylib}`) | — |

폴더 = `NSQL_DRIVER_DIR` > `<설정 폴더>/drivers` · 레이아웃 = `drivers/<id>/<ver>/{nexa-driver.json, nsql_driver_<id>.dll}` · 매니페스트가 없으면 기본 파일 이름으로 찾는다.

| 명령 | 동작 |
|---|---|
| `nsql driver list`(`ls`) | 찾은 확장 표 = id · version · dialect · abi · manifest · path(없으면 `(none)`) |
| `nsql driver path` | 드라이버 폴더 경로 |
| `nsql driver check <id>` | 최신 판을 실제로 올려 함수표 확인 → driver_id · version · dialect · abi · path |
| `nsql driver rm <id>[@<ver>]`(`remove`) | 그 판(또는 그 id 전부)을 지움 · 이 프로세스가 이미 올린 판은 거부 · 휴지통 없음 |

## 3. "최신 버전" 다운로드 규칙 (사용자 요구 ③)

> D-350(10-23) 뒤 = 내장 드라이버도 이 규칙으로 받는다(설치본 = OCI만) · 1급 드라이버 묶음은 한 태그 `drivers-v<ver>`(3-OS pre-release) + 오프라인 번들 · 접속 시 자동 설치 = `driver.auto_install`(C단계).

| 규칙 | 내용 |
|---|---|
| **기본 = 최신** | 설치 시 `GET /repos/<repo>/releases`에서 `tag_prefix`가 맞는 **최신 non-prerelease** 태그를 고른다(GitHub `releases/latest`는 저장소 전체 최신이라 확장별 태그 접두로 다시 거른다). 프리릴리스는 `--pre` 옵션 시에만 |
| **버전 지정** | `nsql driver install oracle-oci@19.25` — SxS(§4)용. `@latest` = 기본 |
| **갱신 확인** | 앱 시작 시 하루 1회(설정 `driver.check_updates` · 기본 켬 · 오프라인이면 조용히 건너뜀) 색인과 각 확장의 최신 태그를 비교 → 상태줄/드라이버 관리자에 "새 버전 x.y.z" 배지. ~~자동 교체는 안 한다~~ → ★ **10-30 밤(D-423) 변경** = 안내 = 요약 한 줄(`duckdb, mssql → 0.1.9`) + 토스트 [모두 갱신](일괄) · [닫기] · **그 드라이버로 접속할 때 자동 갱신**(`driver.auto_upgrade` 기본 on · §3-0b) · 열린 세션은 옛 판을 계속 쓴다(파일을 갈아치우지 않고 새 판을 옆에 설치 · SxS) |
| **Update = 새 버전을 옆에 설치**(SxS) + 프로필의 `driver=` 미지정 항목은 자동으로 최신을 쓴다. 고정(`@ver`)된 프로필은 그대로 → 사용자가 옮긴다 |
| **다운로드 검증** | ① `.sha256` 일치 ② `.sig` Ed25519 검증(본체 내장 공개키 · 실패 = 설치 거부, 우회 옵션 없음) ③ 압축 해제는 임시 폴더 → 검증 후 `drivers/<id>/<ver>/`로 **원자적 rename**(중단돼도 반쪽 설치 없음) |
| **네트워크** | HTTPS 클라이언트는 `rustls` + `webpki-roots`(원장에 이미 ② 계층 항목 · 트리에 tiberius가 끌어온 `rustls`·`ring` 있음) — 자체 HTTP/1.1 최소 구현(리다이렉트 · Content-Length · chunked). GitHub API는 익명 60회/시간 한도 → 색인은 캐시(`drivers/index.json` · ETag) · 토큰은 옵션(사설 저장소용 `NSQL_GITHUB_TOKEN`) |
| **오프라인 설치** | `nsql driver install --file <zip>` — 폐쇄망(사용자 실무 환경 가능성). 검증 규칙 동일 |
| **프록시** | `HTTPS_PROXY` 환경변수 존중(CONNECT 터널) — 1차 |


### 3-0. 접속 시 자동 설치(10-23 · D-350 C단계 · e62752a)

- 접속하려는 방언의 드라이버가 이 빌드에도 드라이버 폴더에도 없으면(오류 -1350) **사용자의 그 접속 동작 안에서** 색인을 읽고 첫 후보 id를 받아 검증·설치한 뒤 한 번 다시 접속한다 · 실패하면 원래 오류에 "auto-install failed: …"를 붙인다(코드 유지).
- 끄는 키 = `driver.auto_install`(기본 켬 · 끄면 종전처럼 -1350 + `nsql driver install <id>` 안내) · 저장소 = `driver.repo` · 상한 = `driver.http_timeout_secs`.
- ★ **10-23 5179fe7 = 시도 전 점검** — `open_auto`가 먼저 `driver_status_for(dialect, ?driver=)`를 보고 Missing이면 `ensure_driver`로 설치한 뒤 연다(점검 뒤에도 -1350이면 한 번 더) · 설치 실패 = **-1351 `ERR_DRIVER_INSTALL_FAILED`** · **접속 테스트 버튼도 같은 길**(종전 = 자동 설치 없이 실패) · 진행 = `TestResult.stage` 틱 → 상태줄·접속 창 베일 · 캐시 색인에 id가 없으면 색인을 한 번 새로 받는다(d0f311d · 26 §8).

#### 3-0-1. 다운로드 직전 도달 게이트(11-10 · 사용자 · D-473 · 2eb3707e)

- **무엇** = 자동 설치·색인 GET **직전**에 `net_gate`(`nsql_drivers::ext::install`) = `nsql_net::probe_reachable` — DNS 해석(스레드 1) + TCP 접속 1회 · 보내는 데이터 0 · 예산 `driver.net_check_ms`(Int 0..10000 · 기본 **1500** · 0 = 끔 · 분류 DBMS ▸ 드라이버) · 프록시(`HTTPS_PROXY`)가 있으면 프록시 호스트로 잰다.
- **닿지 않으면** GET을 시도하지 않고 `InstallErrorKind::Offline` → 접속 경로 오류 **-1352 `ERR_DRIVER_OFFLINE`** · 안내 = GUI 접속·접속 테스트 · CLI `conn test` · 스크립트 오류 = `StDriverOffline`("드라이버 저장소에 닿지 않습니다 … 오프라인 번들로 설치하세요: 보기 ▸ 드라이버 관리자 ▸ 파일에서 설치… 또는 nsql driver install --file <번들.zip>") · 드라이버 관리자·`nsql driver` = `DrvErrOffline`.
- **행위별 1회(사용자)** = 범위 토큰 `NetAction` — install 하나 = 토큰 하나 · `open_auto`(접속 1회 = 설치 + 갱신 + 재시도) · CLI `cmd_driver`(명령 1회 · `update` 여러 개도 확인 1회)가 바깥 토큰을 잡아 첫 통과를 기억 · 마지막 토큰이 끝나면 잊음 · **실패는 기억하지 않는다**(다음 행위에서 다시 잰다).
- **캐시 폴백** = 색인 캐시가 있으면 종전처럼 캐시를 쓴다(오류 없음) · 게이트는 네트워크를 탈 때만.
- 시험 = `crates/nsql-drivers/tests/install.rs` `unreachable_repository_fails_fast_with_offline_kind`(닫힌 포트 → Offline · 색인 단계 미진입 · 5초 안) · V1 = journal 11-10 §5(닫힌 포트 프록시 → 1.6초에 오프라인 안내 · 끔(0) = 종전 "색인을 받지 못했습니다" 2.1초 · 정상 망 = 통과).

### 3-0b. 접속 시 자동 갱신(10-30 밤 · 185차 · D-423 · 사용자)

- **언제** = 사용자가 접속할 때(`nsql-drivers::open_auto`) · 그 접속이 확장 드라이버(Extension{id, version})를 쓰고 `driver.auto_upgrade`(Bool · 기본 **on** · DBMS ▸ 드라이버)가 켜져 있을 때만.
- **판단** = **캐시된 색인**(기동 하루 1회 확인이 받아 둔 것 · 이 단계의 네트워크 0)이 설치판보다 높은 판을 말할 때만(`newer_in_index`) → 그때만 자산을 내려받아 설치(`install(..., Some(latest))`) → 적재 캐시에서 그 id를 잊음(`ext::forget_loaded`) → **이번 접속부터 새 판** · 이미 열린 세션은 Arc로 옛 판을 계속 씀.
- **실패** = 진행 콜백 `upgrade-failed` 안내 뒤 **설치된 판으로 접속**(갱신 실패가 접속을 막지 않는다) · 재시도 없음(다음 접속 때 다시 판단).
- **안내 카드** = 갱신 후보는 id별 하나(SxS로 여러 판이 있으면 가장 높은 판만 비교 · 최신 판이 이미 있으면 후보 아님) · 상태줄 `Driver updates available: duckdb, mssql → 0.1.9`(판이 다르면 `a → x, b → y`) · 토스트 본문 `[Update all] upgrades them now · each driver also upgrades itself when you connect` · 버튼 = **[모두 갱신]**(후보 전부 · 일괄) · **[닫기]**(고정 카드 공통 보조 버튼 · 카드만 사라짐) · 관리자 행의 [Update]는 그 행 하나.
- 네트워크 원장 = [26 §8](26-performance-architecture.md) "접속 시 드라이버 자동 갱신" 행 · 부하원 = [39 §3](39-resource-governance.md).

### 3-1. 구현 메모(10-22 · T-29 1차 · cf22683)

> ★ **10-23 `?driver=` 접속 매개변수**(21 §8) = 접속 문자열로 확장 id를 고른다(`oracle://…?driver=thin|oci`) · 허브 `ext_ids_for(dialect, want)`가 원하는 확장을 후보 맨 앞으로.

> ★ 10-23 cf10a33 = GUI 접속 폼 방언 콤보에 Oracle (Thin)/(OCI) 변형(값 `oracle?driver=thin|oci`) · 5179fe7 = `driver_missing(dialect, want)`가 `?driver=` 대상 id를 안내.

> ★ **Oracle 열기 순서(10-23 b4373fa · 사용자 실기 결함)** = ① 고른 드라이버(`?driver=` > 설정 `oracle.driver` 기본 thin)가 **내장**이면 그것 → ② 그 id의 **설치된 확장** → ③ 확장이 없을 때만 **내장된 다른 판**으로 폴백 → ④ 둘 다 없으면 드라이버 없음(-1350 → 자동 설치) · 종전 = 고른 것이 내장이 아니면 내장 OCI로 조용히 폴백(lite 설치본에서 Thin 확장을 두고 DPI-1047) · f18412b = `nsql conn test`도 같은 스위치(`apply_driver_switches`)와 자동 설치.

> ★ **10-23 첫 릴리스 = `drivers-v0.1.0`**(pre-release · 자산 80 = 7종 × 4 OS zip + `.sig`·`.sha256` + 오프라인 번들 4 + `sha256sums.txt` · 봇 색인 커밋 `1623f21` · 앱 Latest `v0.2.7` 유지) · 하루 1회 갱신 확인 = `driver.check_updates`(색인 캐시 24시간 초과일 때만 GET 1) · journal 10-23 §11·§13.

- **색인 URL**(D-349) = `https://raw.githubusercontent.com/SosomLab/nexa-sql/main/drivers/index.json`(저장소 안 파일 · raw · GitHub **API가 아님** · 익명 한도 없음 · 앱 릴리스와 무관 · 갱신 = 커밋) · ETag 조건부 GET · `<드라이버 폴더>/index.json` + `index.etag` 캐시 1시간 · 실패하면 캐시. 위 표의 "`GET /repos/<repo>/releases`"는 색인에 `latest`가 없거나 `--pre`일 때만(익명 60회/시간 · 태그 접두 `driver-<id>-v` · 프리릴리스 판정 = 버전 문자열의 `-`).
- **자산**(D-349 → D-350) = 같은 저장소 Releases · 태그 **`drivers-v<ver>`** 하나에 전 드라이버(D-350 · D-349의 드라이버별 `driver-<id>-v<ver>`을 대체) · **모두 pre-release**(앱 `releases/latest` 보호) · URL = `https://github.com/SosomLab/nexa-sql/releases/download/drivers-v<ver>/nsql-driver-<id>-<ver>-<os>-<arch>.{zip,sha256,sig}` + 오프라인 번들 `nsql-drivers-all-<ver>-<os>-<arch>.zip` · 앱 배포 워크플로 3곳은 `v*` 태그 릴리스에만 반응(가드 · `drivers-v*`는 `v`로 시작하지 않음).
- **검증 순서** = sha256 → Ed25519(`ext::keys::DRIVER_KEYS` · **키 목록이 비면 설치 거부 · 우회 옵션 없음**) → `drivers/.tmp/<pid>-<ns>/pkg`에 풀기(공통 최상위 폴더 1개 벗김) → 매니페스트 `nexa-driver.json` id·version·protocol 대조(ABI 불일치 = 거부) + 라이브러리 존재 → `drivers/<id>/<ver>/`로 **원자적 rename** · 이미 있으면 거부(`--force` = 교체).
- **HTTPS** = 새 크레이트 `nsql-net`(rustls 0.23 + webpki-roots 1 · 프록시 CONNECT · 상한) — 위 표의 "tiberius가 끌어온 `rustls`·`ring`"은 136차 뒤 rustls 0.23 + aws-lc-rs(MySQL·Oracle Thin과 공유)로 바뀜.
- **갱신 확인 자동(하루 1회)** = ✅ 10-27 구현(D-364 기동 확인 · D-423 · 11-01 정합) · (이력) 아직 없음(2차 · `driver.check_updates` + GUI 배지) · 지금은 `nsql driver update --check` 수동만.
- CLI = `nsql driver search [<text>] [--refresh]` · `install <id>[@<ver>] [--pre] [--force]` · `install --file <zip>` · `update [<id>] [--check]` · 설정 `driver.repo` · `driver.http_timeout_secs` · 토큰 = `NSQL_GITHUB_TOKEN`.

## 4. DBMS 버전별 호환 — SxS가 필요한가 (사용자 요구 ④ 조사)

### 4-1. 조사 결과

| DBMS | 클라이언트/드라이버 ↔ 서버 하위 호환 | SxS 필요 |
|---|---|---|
| **Oracle** | Oracle 지원 매트릭스(Doc 207303.1): **서버 23ai ← 클라이언트 19c·21c·23ai만**. 반대로 **구형 서버 11.2.0.4·12.1.0.2는 19c 클라이언트까지**(21c/23ai 클라이언트는 12.1 이하 미지원). 즉 한 조직에 11g/12c 레거시와 23ai가 공존하면 **Instant Client 두 판(19c + 23ai)이 동시에 필요**하다 — Toad도 19.3 + 23.7을 함께 번들한다([04 §Toad](04-oracle-tools.md)). ★ 결정적 제약: ODPI-C(kubo `oracle`)는 **프로세스당 Oracle 클라이언트 라이브러리를 한 번만 로드**(`dpiContext_createWithParams(oracleClientLibDir)` 첫 호출이 고정 · python-oracledb `init_oracle_client()`도 1회 규칙) → **접속별로 다른 버전을 쓰려면 드라이버가 별도 프로세스**여야 한다(§2-2가 SxS의 전제). 공식 순수 Rust thin(`oracledb`) GA 후에는 클라이언트 자체가 사라져 SxS 필요가 줄지만, thin이 지원하는 서버 하한(공식: 12·18·19·21·26)도 있으므로 OCI 확장은 레거시(11g)용으로 남는다. **09-13 스파이크**: beta.3이 사용자 19c에 Instant Client 없이 157ms 접속 ✓ — 그러나 OUT 바인드·REF CURSOR API 부재로 세션 변수 엔진에 아직 부적합(D-22) | **★ 예(1급)** |
| **SQL Server** | TDS는 하위 호환이 넓다 — tiberius = TDS 7.2+(SQL Server 2008+) 한 드라이버로 2008~2025·Azure. 갈리는 지점은 **TLS**: 2008/2008R2/2012 미패치 서버는 TLS 1.0/1.1만 → rustls(1.2+ 전용)로 못 붙는다(native-tls는 OS 정책 따라감) · TDS 8.0 strict(2022+) · Entra 인증. → "레거시 TLS 허용" **변종 빌드 1개**로 충분(SxS 아님 · 확장 `mssql-legacy-tls`) | 낮음(변종 1) |
| **PostgreSQL** | 와이어 프로토콜 v3(7.4~17) 단일 · SCRAM(10+)은 드라이버가 이미 지원 | 아니오 |
| **MySQL/MariaDB** | 프로토콜 호환 · `caching_sha2_password`(8.0)·MariaDB 분기는 드라이버 옵션 | 아니오 |
| **SQLite** | 파일 형식 안정 · bundled 한 판 | 아니오 |
| **Tibero · Altibase · CUBRID(ODBC)** | 벤더 ODBC 클라이언트가 **서버 메이저별로 다르다**(Tibero 6 ↔ 7 클라이언트 · Altibase 6/7). ODBC 드라이버 관리자 자체가 이름별 다중 등록을 지원하지만 우리는 확장 폴더에 벤더 클라이언트를 버전별로 두고 `driver=`로 고른다 | **예(3급)** |
| JDBC 래퍼 확장 | JDK + 드라이버 jar 버전 조합 — 확장이 자체 관리 | 확장 몫 |

**결론**: SxS는 **Oracle OCI와 ODBC 계열에 실제로 필요**하고, 그 전제(프로세스 격리)는 §2-2와 일치한다. 나머지는 단일 최신판 + 변종 1~2개면 된다. 따라서 저장소 구조는 **모든 확장에 버전 폴더를 두되**(균일한 관리 UI), `sxs: false`인 확장은 Update 시 구버전을 자동 정리 제안한다.

### 4-2. 로컬 보관 구조 (Windows SxS 유추 — 버전 폴더 · 참조 카운트 · 고아 정리)

> ★ **동봉 런타임(10-23 · D-351 DuckDB)** = 드라이버 cdylib 옆에 런타임 라이브러리를 같이 둔다(`drivers/duckdb/<ver>/` = `nsql_driver_duckdb.dll` + `duckdb.dll` ≈ 58 MB) · 로더 검색 경로 = Windows `LoadLibraryExW(LOAD_WITH_ALTERED_SEARCH_PATH)`(cdylib 폴더의 DLL 우선 · PATH의 다른 duckdb.dll보다 먼저) · Linux/macOS = rpath `$ORIGIN`/`@loader_path`(build.rs) · 패키징 = `package-drivers.py`의 `BUNDLED` 표(`build/libduckdb-sys-*/out`에서 런타임을 찾아 zip에 넣음) · 시험 도우미·build.rs가 개발 빌드 `target/<profile>`에도 복사.
> ★ **10-25 D-361 · D-362** = Db2 확장 드라이버 `nsql-driver-db2`(순수 Rust DRDA · id `db2` · 런타임 없음) · ODBC 확장 = unixODBC 정적 동봉(`vendored-unix-odbc` · `.so` 23.7 MB · ldd libodbc 0) + 상대 Driver 경로 해결기 → 두 확장 모두 **드라이버 폴더만으로 완결**.
> ★ **Db2 · Access(10-25 · D-359/D-360)** = (Db2는 10-25 갱신 = 네이티브 DRDA 확장 드라이버 `nsql-driver-db2` 예정 · D-361 · 아래는 ODBC 폴백) 새 드라이버 패키지 없음 — 내장 ODBC 어댑터(확장이면 id `odbc`) 위 방언 · 벤더 런타임(clidriver · ACE)은 사용자 설치 · 앱은 동봉하지 않는다(재배포 조건 원문 미확인).
> ★ **ClickHouse(10-24 · D-354)** = 동봉 런타임 없음(순수 Rust cdylib · `drivers/clickhouse/<ver>/` = 드라이버 하나 + 매니페스트) · id `clickhouse` · `nsql_abi::DRIVER_VERSION` 0.1.2 → **0.1.3** · 색인 `drivers/index.json` latest 0.1.3 · `drivers.yml` 빌드 목록에 추가(자산은 `drivers-v0.1.3` 릴리스가 만든다 — 그 전 `driver install clickhouse` = "자산 없음").

> ★ **ODBC = 전 OS 확장(10-23)** = `nsql-driver-odbc`의 `cfg(windows)` 게이트 제거 · Linux/macOS는 시스템 **unixODBC**(드라이버 관리자 `libodbc`) · CI = apt `unixodbc-dev`/`odbc-postgresql` · brew `unixodbc`.
```text
<사용자 설정 폴더>/nexa-sql/drivers/          ([21]과 같은 뿌리 · 여러 인스턴스 공유 · 원자적 rename 설치)
├─ index.json (+ .etag)                        색인 캐시
├─ oracle-oci/
│   ├─ 19.25.0/ nexa-driver.json · nsql-driver-oracle-oci.exe · instantclient/(oci.dll …) · LICENSE
│   └─ 23.7.0/  …
├─ mssql-legacy-tls/0.1.2/ …
└─ tibero-odbc/7.2.1/ …
```
- **선택 규칙**: 프로필 `driver=<id>@<ver>` 고정 → 그 버전. `driver=<id>` 또는 미지정 → 설치된 것 중 **최신** · 없으면 대화상자가 "Download <id> 최신" 제안. 접속 실패가 **서버 버전 불일치**(ORA-28040 등)면 오류 메시지에 "호환 버전 x.y 설치" 힌트(`compat` 표에서).
- **참조 카운트**: 프로필들이 `driver=`로 가리키는 버전 · 현재 열린 세션이 쓰는 버전(프로세스 살아 있음)을 관리자가 계산해 보여준다.
- **여러 인스턴스**: 설치는 임시 폴더 → rename이라 다른 인스턴스가 반쪽을 볼 일이 없다. 삭제는 다른 인스턴스가 쓰고 있을 수 있으니 **실행 파일 잠금 확인 후 실패 시 "다음 시작 때 삭제" 표식**(`.trash` 이동) — Windows에서 실행 중 파일은 삭제되지 않는다.

## 5. 관리 — 목록 · 설치 · 갱신 · **삭제** (사용자 요구 ④ UI)

### 5-1. CLI `nsql driver`

> ★ **오프라인 전체 번들(10-23 · D-350 C단계)** = `nsql driver install --file nsql-drivers-all-<ver>-<os>-<arch>.zip` · 번들 = 자산 zip이 든 zip(`is_bundle`) → 이 OS 자산(`-<os>-<arch>.zip`)마다 옆 `.sig`(필수)·`.sha256`로 검증 설치(`install_bundle`) · 자산별 결과 표 · 서명이 틀린 자산만 실패 · 다른 OS 자산은 건너뜀.
```text
nsql driver list [--all]            설치본: ID · 버전 · 방언 · 클라이언트(예 Instant Client 19.25) · 크기 · 사용 프로필 수 · 최신 여부(⬆ x.y.z)
                                    --all = 색인의 미설치 확장까지
nsql driver search [<키워드>]        색인 검색
nsql driver install <id>[@ver] [--pre] [--file <zip>]
nsql driver update [<id>|--all]     새 버전을 옆에 설치(고정 프로필은 그대로)
nsql driver rm <id>@<ver> [--force] 삭제 — 프로필이 참조하면 목록을 보여주고 거부(--force = 그 프로필들의 driver= 를 최신으로 옮기고 삭제)
nsql driver prune                   어떤 프로필도 안 쓰고 최신도 아닌 버전 일괄 삭제(확인 프롬프트)
nsql driver path                    drivers/ 폴더
```
### 5-2. GUI 드라이버 관리자 (DBeaver Driver Manager 대응 · 접속 대화상자 `Driver Settings`에서도 열림)

> ✅ **구현 1차(10-23 · d1ffc6d)** = View ▸ Driver Manager(메뉴 id `view.drivers` · `Msg::MnDrivers` · 10-27 표기 정정) · 표 = ID·이름·방언·**내장**(10-23 07cd0d9 · `builtin_version(id)`)·설치본·최신·상태(내장 있으면 "내장 x ≠ 확장 y" / "내장 = 확장 x" / "내장 x · 확장 최신 y" / "내장 x" · 접속은 내장 우선 · **개발 빌드 = 기본 feature `drivers-builtin`이라 전부 내장 · 설치본(lite)만 확장**) · [파일에서 설치…] 필터 = `*.zip`·전체(b47a62d) · [색인 새로 고침][설치/갱신][삭제][확인] · 워커 스레드 · 창 열기 = 네트워크 0 · CLI와 같은 `ext::install` 코어 · ★ 10-23 `fbe5001` = [파일에서 설치…](zip·오프라인 번들) ✅ · 갱신 배지(`driver.check_updates` · 하루 1회 · 상태줄 안내 · 자동 교체 없음) ✅ · **남은 것** = 접속 대화상자 [Driver Settings]/[Download…] 버튼 · 검색 칸 · [Update all]/[Prune] · 참조 카운트 · 휴지통.
```text
┌ Drivers ───────────────────────────────────────────────────────────────────────────┐
│ [검색…]                                        [Download…] [Update all] [Prune]    │
│ ID · 이름            버전       클라이언트          크기    프로필  최신    상태       │
│ ▾ oracle-oci  Oracle(OCI)                                                          │
│     23.7.0             Instant Client 23.7   112MB   3      ✓                     │
│     19.25.0            Instant Client 19.25   98MB   1(erp-11g)      [Delete]     │
│ ▸ mssql-legacy-tls     0.1.2                  6MB    0      ⬆0.1.3   [Update]     │
│ ▸ tibero-odbc          7.2.1   Tibero 7 client 40MB   0             [Delete]     │
│ (색인 · 미설치) altibase-odbc · cubrid-odbc · jdbc-bridge …            [Download]  │
├──────────────────────────────────────────────────────────────────────────────────────┤
│ 선택: oracle-oci 19.25.0 — 호환 서버 11.2.0.4~21c · 사용 프로필: erp-11g · 경로 …     │
└──────────────────────────────────────────────────────────────────────────────────────┘
```
- **Delete** 규칙 = CLI `rm`과 동일(참조 프로필 있으면 대화상자로 목록 + "프로필을 최신으로 옮기고 삭제" 선택). 열린 세션이 쓰는 버전은 Delete 비활성(툴팁에 세션 이름).
- ★ **올라간 드라이버 삭제(10-23 · a888ae2)** = 언로드하지 않는다(FreeLibrary 뒤 접근 위반 실측) · 못 지우는 파일은 `<드라이버 폴더>/.trash/<id>-<ver>-<pid>-<n>/`로 옮기고 `.delete-pending`에 기록 · 목록에서 즉시 빠짐 · 올라간 판은 재시작까지 쓰임(상태 "삭제됨 - 올라간 드라이버는 재시작까지 그대로 쓰입니다") · 다음 GUI·CLI 기동 때 `sweep_pending()`이 정리.
- ★ 문구(10-23 d0f311d) = 진행 단계 Msg(색인 받는 중… · 내려받는 중 · 검증 중… · 설치 중… · 설치됨) · 오류 = 종류별 짧은 Msg + 상세는 로그 · 삭제할 설치본 없음 안내 · 설치 완료 때 같은 id가 올라가 있으면 "재시작하면 새 판" · 창 기본 860×400.
- 트리·표는 nexa-ctl `Tree` + 컬럼(dir2 `widgets/columns` 이관 U-2 전에는 고정 폭 텍스트).
- ★ **다중 선택 + 묶음 동작(10-27 · 140차 win · D-364 · T-437)** = 파일 그리드와 같은 규칙(클릭 = 단일 선택 · Ctrl+클릭 = 토글 · Shift+클릭 = 범위 · ↑↓/Home/End/PageUp·PageDown = 이동 · Shift+이동 = 범위 · Ctrl+이동 = 캐럿만 · Space = 토글 · Ctrl+A = 모두 · 선택 모델 = `driver_win` `Sel` 순수 · 시험 `driver_win::tests`) · 버튼은 **선택 묶음**에 적용 = `[설치/갱신 (n)]` · `[삭제 (n)]` · `[확인 (n)]`(n = 대상 수) · 설치는 **대기열로 하나씩**(`Installing {0} ({1} of {2})…`) · 끝에 요약(`Done - n installed/updated, m failed`).
- ★ **갱신 알림 + [갱신] 클릭(10-27 · D-364)** = 기동 확인(`driver.check_updates` · 하루 1회 · 색인 캐시 24시간 초과)이 새 버전을 찾으면 고정 토스트 "Driver updates available — {목록} - [Update] installs the newer versions of the installed drivers"(상태줄·로그에도) · [갱신] = 메뉴 동작 id **`drivers.update_installed`** = **설치된 드라이버 중 새 버전이 있는 것만** 대기열로 설치(색인 전체 아님) · 누르기 전엔 교체 없음 · 접속 시 자동 설치(D-350)는 없을 때만 · 자체 시험 기동 명령 **`drivers.check_updates`** = 조건(24시간·하루 1회) 없이 지금 확인.

## 6. 보안·라이선스
- 서명 검증은 **필수·우회 불가**(사용자 폴더의 실행 파일을 네트워크에서 받아 실행하는 경로이므로). 배포 키는 본체 소스에 공개키 상수 · 개인키는 릴리스 파이프라인 시크릿(nexa-dir 17 · clip 릴리스 파이프라인 계승). ✅ **구현됨(10-23 · D-348 · 6942993)** = 공개키 `drv-v1`(지문 `8CFVCNTJ`)이 `crates/nsql-drivers/src/ext/keys.rs` `DRIVER_KEYS`에 내장 · 키 목록이 비면 설치 거부(우회 없음) · 비밀키 봉투 = 사용자 PC(91 규약) · 파이프라인 시크릿 = 첫 pre-release 때.
- 서드파티 확장(다른 저장소)은 **그 저장소의 공개키를 사용자가 승인**(첫 설치 때 지문 표시 · `trusted-keys.conf`에 저장) — 승인 전 실행 없음.
- Oracle Instant Client 동봉은 OTN 라이선스 조건 확인(D-1) — 조건이 막히면 확장은 **"사용자 다운로드 안내 + 경로 지정"** 모드로 동작(§4 `client.kind`로 외부 경로 허용).
- 확장 프로세스는 본체와 같은 사용자 권한 — 1차. 권한 강등(seccomp·Job Object)은 clip `nclip-imgdec` 선례로 2차.

## 7. 단계 (백로그 · 순서가 중요 — 프로토콜 없이 다운로드는 의미 없음)

> ★ **원안(09-13) 표** · 실제 이행 = T-27 = cdylib 로더(`nsql-driver-dyn` · ABI v2)로 개정 · T-30 = ✅ 대체됨(D-350 · OCI = 설치본 내장 유지) · 현행 = §0 · §0-1(11-01 정합).

| 순서 | ID | 내용 | 검증 |
|:--:|---|---|---|
| 1 | **T-27** | `nsql-driver-rpc` — stdio JSON-RPC 프로토콜 v1(프레임 · 메서드 · Value 인코딩) + 프록시 `Session` + **참조 구현 = 내장 SQLite를 프로세스로 감싼 `nsql-driver-sqlite-rpc`**(테스트용) | 기존 nsql-run 테스트를 RPC 세션으로 그대로 통과 |
| 2 | **T-28** | `nsql-ext` 크레이트 — `drivers/` 레이아웃 · `nexa-driver.json` · 버전 선택 규칙 · 참조 카운트 · 삭제/휴지통 · `nsql driver list/rm/prune/path` | 단위 테스트(임시 폴더) |
| 3 | **T-29** | GitHub 다운로드 — 색인 · 최신 태그 해석 · HTTPS(rustls) · sha256 · Ed25519 검증 · 원자적 설치 · `install/update/search` · 갱신 배지 · 오프라인 `--file` | 실기: ~~`SosomLab/nexa-sql-drivers`~~ → nexa-sql 저장소의 첫 드라이버 pre-release **`drivers-v0.1.0`**(D-350 · `drivers.yml` · 사용자 시크릿 2 등록 뒤) + `drivers/index.json` 자동 갱신 커밋 |
| 4 | **T-30** | Oracle OCI 확장 — 현 `nsql-driver-oracle`(kubo)을 RPC 프로세스로 분리 · Instant Client 19/23 두 판 SxS · 프로필 `driver=` · ORA-28040 힌트 | integration(Oracle Free 23ai) + 구형 서버는 사용자 실기 |
| 5 | **T-31** | GUI — DBeaver식 접속 대화상자(§1) · 로그인 리스트 · 드라이버 관리자(§5-2) | 사용자 실기 |

**본체에 남는 내장 드라이버**: ★ D-350 = **Oracle OCI만**(설치본 lite) · 나머지 = 확장 · (이력 원안 = SQLite · MSSQL(tiberius) · (M4) PG · MySQL · Oracle thin(GA 후)). 내장/확장은 사용자에게 같은 "드라이버" 목록에 보이고, 내장은 `built-in` 배지 · 삭제 불가.

## 8. 열린 결정
- **D-19** 드라이버 저장소 구성 — 단일 `nexa-sql-drivers`(확장별 태그 접두) vs 확장별 저장소. 권장 = 단일(색인·CI 한 곳) + 서드파티는 별도. → ✅ **D-349(10-22 · 사용자)로 대체** = 별도 저장소 없이 **nexa-sql 저장소 안**(색인 `drivers/index.json` · 태그 `driver-<id>-v<ver>` pre-release) · 서드파티는 색인 `repo`로 별도 저장소.
- **D-20** Oracle OCI 확장의 Instant Client 동봉 여부(D-1과 통합) — OTN 조건 확인 후.
- ✅ **D-21 = D-423으로 닫힘**(`driver.check_updates` 켬 · 자동 갱신 기본 on · §3 갱신 확인·§3-0b · 11-01 정합) · (이력) **D-21** 갱신 확인 기본값(켬 권장 · 폐쇄망 배포는 설정으로 끔).

## 9. 접속 폼의 "바뀜" 표시와 Save 유도 — 설계(사용자 09-19 · 구현 = T-131)

**목표**: 어떤 칸이 저장본과 다른지 한눈에 · Save를 눌러야 함을 놓치지 않게 · 바꾼 것을 잃는 순간(다른 프로필 불러오기 · 창 닫기)에만 묻는다(DR-30 규칙 그대로).

| 항목 | 결정 | 이유 |
|---|---|---|
| 기준본 | `fill()`로 불러온 스펙(+이름 · 저장 비밀번호 여부)을 **스냅숏**으로 보관 · New는 빈 스냅숏 | "바뀜" = 지금 값 ≠ 스냅숏(칸별 비교 · 공백 정규화) |
| 칸 표시 | 입력란 **왼쪽 안쪽 2px 강조색 띠** + 라벨 끝 `•`(예: `Host •`) | 편집기의 줄 변경 표시(`editor.diff_marks`)와 같은 어휘 — 새 기호를 배우지 않는다 · 테두리 색을 바꾸는 방식은 포커스 링과 겹친다 |
| 콤보(DB 종류)·체크(Save password) | 같은 띠(컨트롤 왼쪽) | 텍스트박스와 동일 규칙 |
| Save 버튼 | 바뀐 칸이 하나라도 있으면 **강조색(Accent) + 라벨 `Save •`** · 툴팁 "저장하지 않은 변경 n개" · 없으면 기본 | 툴바 Commit 배지와 같은 문법(대기 = 강조) |
| 상태줄(폼 아래) | 바뀐 동안 `● 변경됨 — Save로 저장` 한 줄(Test/Connect 결과가 오면 그 결과가 우선 · 결과 뒤에도 바뀜이 남아 있으면 `· 미저장`) | 상태는 한 번에 하나 규칙 유지 |
| 목록 | 폼이 바뀐 프로필의 이름 뒤 `*`(편집기 탭의 더러움 표시와 같음) | 목록만 보고도 알 수 있게 |
| 잃는 순간 | 다른 프로필 불러오기 · New · 창 닫기 · 삭제 때 바뀜이 있으면 **저장 / 버림 / 취소** 팝업(`open_tx_guard`와 같은 부품) · Test/Connect는 폼 값으로 그냥 시도(저장 불필요) | 묻는 것은 잃을 때만 |
| 되돌리기 | 라벨 `•` 클릭 = 그 칸만 스냅숏으로 · 폼 우클릭 "변경 취소" = 전부 | 실수 복구 한 번에 |
| 초기화 | Save 성공 · 불러오기 · New → 스냅숏 갱신 · 띠 전부 꺼짐 | — |
| 프로필 변수(10-27 · T-153 후속 2) | `Dirty::Vars` = 폼의 변수 목록 ≠ 스냅숏 → [프로필 변수 (n)…] 버튼 **왼쪽 띠** + Save • · 잃는 순간 지킴이 그대로 | 변수도 폼의 한 칸으로 다룬다 |

**부품**: nexa-ctl `TextBox::set_modified(bool)`(왼쪽 띠 · `Combo`·`Checkbox`에도 같은 세터) · 버튼은 기존 `ToolTone::Accent`/라벨 교체 · 팝업은 기존 확인 팝업 재사용. 판정은 순수 함수 `dirty_fields(snapshot, form) -> Vec<Field>`(MC/DC: 칸별 · 공백만 다른 경우 · 비밀번호 저장 체크만 바뀐 경우).

**탭 표식 색(같은 날 결정)**: S(공유) = 초록(연결됨 · 평상시) · P(전용) = 강조색 파랑(예외적·격리된 연결 = "이 탭만 다르다") · 미연결/끊김 = 흐림(+ 끊김 확인은 빨강 플러그).

**구현 현황(10-30 · 180차 · T-131 잔여 ✅)**: 바뀐 칸 라벨(` •`) 클릭 = 그 칸만 저장본으로 되돌림 · 폼 입력란 밖 우클릭(바뀐 채) = "변경 취소" · 폼에 불러와 고치던 프로필을 Delete = 지킴이(버림 = 5초 무장 버튼 · 취소).

## 10. 로그인 **필수 항목** 식별 — 조사·설계(사용자 09-19 · 확인 대기 → 구현 = T-133)

> ★ **11-21 T-133(D-484 ① · 권장 D-115 "두지 않음"을 뒤집은 사용자 결정)** = 비밀번호 필수 항목의 예외 스위치 — 접속 창 폼 사용자 줄 오른쪽 **"비밀번호 없음"** 체크(`no_pw`) · 켜면 비밀번호 칸을 필수에서 빼고(`no_pw_exempt` MC/DC) 빈 비밀번호를 보낸다 · 프로필 키 `nopassword=on`([21 §14](21-connection-profiles.md)) · 체크하면 "비밀번호"·(Oracle) "사용자" 라벨의 필수 점(●)도 뗀다(2d066ff9 · 11-21 관찰 1 수정) · [journal 11-21 §20](journal/2026-11-21.md).
> ★ **11-21 Oracle 역할 콤보(D-487 ③ · a4a0ac9d)** = 접속 창 폼 DB 종류 줄 오른쪽 **"역할/Role"** 콤보(일반 · SYSDBA · SYSOPER · 값 = 대문자) — Oracle일 때만 보이고 다른 DBMS는 DB 종류 콤보가 줄 전체 · 프로필 키 `role=`([21 §15](21-connection-profiles.md)) · V1 = 한/영 라벨 잘림 없음 · `role=sysdba` 프로필을 채우면 SYSDBA · 폼 저장 뒤에도 `role=SYSDBA` 유지 · [journal 11-21 §26](journal/2026-11-21.md).


**요구**: 접속 폼에서 "무엇을 채워야 접속/저장이 되는가"를 사용자가 **보고 알 수 있게** · 빠졌을 때 **어느 칸인지** 짚어 준다. 지금은 `from_parts`가 호스트/파일 경로만 검사하고 나머지는 드라이버 오류 문장("ORA-01017" 등)으로 돌아와 어느 칸이 문제인지 알 수 없다.

### 10-1. 조사 — 다른 도구는 어떻게 하나

| 도구 | 필수 표시 | 빠졌을 때 | 비고 |
|---|---|---|---|
| Azure Data Studio | 라벨 뒤 **빨간 `*`**(Server · Authentication type · 인증별 User/Password) | **Connect 비활성** + 칸 아래 "This field is required" | 폼 규칙이 가장 명시적 |
| DBeaver | 표시 없음 | Test/Finish 때 대화상자("Host is required" 류) · 드라이버 오류 그대로 | 필수 집합은 드라이버 descriptor(`<parameter>`)가 가짐 |
| DataGrip | 표시 없음 · 칸 비면 URL 미리보기가 어긋남 | Test Connection 오류 풍선 | URL이 곧 검증 |
| SSMS | Server name만 · 표시 없음 | Connect 실패 대화상자 | 인증 종류가 User/Password 필요 여부를 정한다 |
| TablePlus · Navicat | 표시 없음 | 드라이버 오류 | — |
| 웹 폼 관례(WCAG · GOV.UK · Material) | 필수 `*` **또는** 대부분 필수면 **선택 칸에 "(optional)"** | 제출 시 첫 오류 칸으로 포커스 + 칸 옆 사유 | "비활성 버튼 + 이유 없음"은 나쁜 패턴(왜 못 누르는지 모른다) |

**결론**: 명시적 표기(Azure Data Studio) + 제출 시 지목(웹 관례). 버튼은 **비활성화하지 않는다** — 누르면 빠진 칸을 표시하고 첫 칸으로 포커스(사용자의 다음 동작이 한 번의 입력으로 이어진다 · CLAUDE.md 팝업 규칙과 같은 정신).

### 10-2. 필수 집합 — 방언 × 동작

"필수"는 **동작마다 다르다**: Save는 이름이 필요하고 비밀번호는 없어도 되며(저장 안 함 체크) · Test/Connect는 자격이 필요하다.

| 방언 | Test / Connect | Save | 선택(optional) | 근거 |
|---|---|---|---|---|
| Oracle | Host · Database(서비스/SID) · User · Password | Name · Host · Database · User | Port(기본 1521) · Schema | 서비스 없이는 접속 불가 · OS 인증(`/`)은 미지원 |
| PostgreSQL | Host · User · Password | Name · Host · User | Port(5432) · Database(비면 libpq 규칙 = 사용자 이름) · Schema | `trust` 인증은 비밀번호 없이 되지만 **인라인 규칙(52 §4)과 같게 필수** — 예외는 T-132 |
| SQL Server | Host · User · Password | Name · Host · User | Port(1433) · Database(로그인 기본 DB) | Windows 인증 미지원(mac/linux) |
| SQLite | Database(파일 경로 · `:memory:`) | Name · Database | 전부 | 자격 없음 |

원장은 **한 곳**: `nsql_core::Dialect::login_fields() -> &'static [LoginField]`(`LoginField { field, required_for: Connect | Save | Both, default: Option<&str> }`) — 폼·CLI(`nsql connect`의 인자 검사)·확장 드라이버 매니페스트(§2-3 `fields`)가 같은 표를 본다. 폼에 하드코딩하지 않는다([30](30-architecture-patterns.md) 포트+레지스트리).

### 10-3. 표시·동작 설계

| 항목 | 결정 |
|---|---|
| 라벨 | 필수 칸은 라벨 뒤 **`*`**(예: `Host *`) — 방언을 바꾸면 따라 바뀐다(Oracle Database `*` · PG Database 없음). `*`는 항상 · `•`(바뀜)와 겹치면 `Host * •` |
| 빈 필수 칸 | 평소에는 표시 없음(입력 중에 빨갛게 하지 않는다). **동작(Test/Connect/Save)을 누른 순간** 빠진 칸에 **경고색 띠**(바뀜 띠 자리 · 경고 > 바뀜) + 상태줄 `Required: Host, Password` + **첫 빠진 칸으로 포커스** · 그 칸에 글자를 넣으면 띠 즉시 해제 |
| 버튼 | 비활성화하지 않는다(이유를 알 수 있게) — 행 버튼(목록 아이콘)은 종전대로 `row_ready`(비밀번호 있음 ∨ SQLite)만 |
| 플레이스홀더 | 선택 칸은 `(optional)`을 뒤에 — Port는 기본값 숫자를 그대로 |
| 비밀번호 | Connect/Test 필수(SQLite 제외) · Save는 아님(저장 안 함 = 접속 때 세션 비밀번호/T-132) |
| CLI | `nsql connect`/`--target` 검사도 같은 표 → "Password required — …"(이미 워커에서 · 09-19) |
| 판정 | 순수 함수 `missing_fields(dialect, action, form) -> Vec<Field>`(MC/DC: 방언 4 × 동작 2 × 칸별 빈 값) |

**부품**: nexa-ctl `TextBox::set_warning(bool)`(경고색 띠 · `set_modified`와 같은 자리 · 우선순위 경고 > 바뀜) · 라벨 `*`는 폼이 그린다 · 포커스 이동은 기존 `own_focus`.

**열린 결정(사용자 확인)**: D-115 PostgreSQL `trust`·Oracle OS 인증처럼 비밀번호 없는 접속을 허용하는 스위치를 둘 것인가(권장: 두지 않음 · T-132 비밀번호 변수/모달로 대신) · D-116 `*` 대신 "(optional)" 표기만 쓸 것인가(권장: `*` — 필수 칸이 적고 방언마다 달라 `*`가 더 명확).

### 10-4. 표식의 크기·자리(사용자 09-20 Mac 캡처 · journal 83차)

필수(빨강)와 바뀜(파랑) 표식은 **같은 원**이다 — 지름 `MARK_D` 6 · 글자와의 간격 `MARK_GAP` 4 · 글자 줄의 **세로 가운데**(+1px 시각 보정 — 소문자 높이 기준으로 보면 기하 중심이 위로 떠 보인다). 라벨 · 방언 콤보 · Save 버튼 · 상태줄 범례가 `connect.rs mark_dot()` 하나로 그린다(종전 = 별표 글리프와 원이 섞여 크기·기준선이 달랐다). Save 버튼의 글자는 늘 "Save" — 바뀜은 원으로만.


**구현 현황(10-30 · 180차 · T-133 CLI ✅)**: CLI도 같은 원장(`Dialect::login_required`)으로 접속 전 검사(`ConnectSpec::missing_login`) — 빠지면 서버로 아무것도 보내지 않고 `Missing required connection field(s) for {방언}: {칸}` + 종료 2 · Oracle 예외 = `user@TNS` · `/ as sysdba`(D-400) · 비밀번호는 종전대로 env/프롬프트 · D-115(비밀번호 없는 접속 스위치)는 대기.
