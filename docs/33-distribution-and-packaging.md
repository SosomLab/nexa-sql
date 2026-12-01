# 33 · 배포판 설계 — 설치본만(포터블 없음) · 목적별 실행파일 · 공유/정적 라이브러리 분리 · macOS 일관성

> **요청**(사용자 09-15): *"포터블 배포는 하지 않을 것 · 목적별 실행파일을 분리하고 공유/정적 라이브러리도 별도 구성해서 설치본으로 배포 · macOS의 특징을 최대한 고려해 일관성 있는 배포판"*.
> **선행**: [22 드라이버 확장](22-driver-extensions.md)(SxS 드라이버 프로세스) · [25 §9](25-license-tiers-and-server.md)(저장소 분리) · nexa-clip `packaging/`(3-OS 파이프라인 · choco/winget/homebrew/linux) · [01 아키텍처](01-architecture.md).
> **상태**: ✅ **DR-27**(→ **D-78 포터블 모드 재검토(⏸ 보류 D-381) · 09-17 사용자 "큰 방향성에서는 포터블 배포도 고려"** · §0-1) · **DR-32**(09-16: D-49 MSI · D-50 pkg 링크) · **T-72/T-62 ✅ 09-16 49차**(맥 실기 pkg/dmg · MSI/deb/rpm은 CI · 서명·매니페스트 후속 · [journal 49차](journal/2026-09-16.md)).

---

## 0. 원칙

1. **설치본이 기본.** 사용자 데이터·설정·프로필은 **OS 사용자 폴더**(`%APPDATA%\nexa-sql` · `~/Library/Application Support/nexa-sql` · `~/.config/nexa-sql`). 확장 드라이버도 그 아래 **`<설정 폴더>/drivers/<id>/<ver>/`**(설치본은 비워 둔다 · 환경 변수 `NSQL_DRIVER_DIR`가 있으면 그 폴더 · T-27 ③ 10-22). **포터블 모드는 D-78로 재검토(⏸ 보류 D-381)(09-17 사용자)** — 설계 조건: exe 옆 `data\`(또는 `NSQL_HOME`)가 있으면 **그 폴더를 사용자 폴더로**(설정·프로필·툴바 배치·최근 파일 = 한 파일 트리 · 코드 경로는 지금의 `NSQL_HOME` 규약 그대로) · 자동 갱신·OS 등록(연결 프로그램·PATH) 없음 · zip 채널은 MSI/pkg와 같은 산출물에서 · 기기 키(DPAPI)·라이선스 기기 ID는 포터블에서 어떻게 할지 결정 필요. **그 전까지 새로 저장하는 상태는 전부 설정 레지스트리/`NSQL_HOME` 아래**에 둔다(exe 옆 파일 금지).
2. **실행파일은 목적별로 나눈다** — GUI · CLI · (드라이버 프로세스) · (라이선스 도구). 한 exe에 여러 모드를 욱여넣지 않는다(`nexa-sql --cli` 같은 것 없음).
3. **공통 코드는 라이브러리로 한 번만** — Rust 크레이트(`nsql-core/script/run/io/catalog/…`)는 **정적**(rlib · 각 exe에 링크). OS/외부 런타임(Oracle Instant Client · 향후 ODBC)은 **공유 라이브러리로 별도 위치**에 두고 실행 시 로드한다. 설치본 안에서 한 사본을 모든 exe가 공유.
4. **3-OS에서 같은 레이아웃 의미** — 폴더 이름과 역할이 같고, OS 관례(macOS `.app` 번들 · Windows `Program Files` · Linux FHS)에만 맞춘다.
5. **서명·검증은 파이프라인 단계**(DR-20 코드 서명은 별도 요청 시 · 다운로드 산출물 sha256 + Ed25519는 [22 §4](22-driver-extensions.md)).

---

## 1. 산출물(실행파일 · 라이브러리)

| 산출물 | 종류 | 무엇 | 링크 |
|---|---|---|---|
| `nexa-sql` (`Nexa SQL.app` on mac) | exe(GUI) | 편집기·그리드·탐색기·접속 창 | 정적 Rust 크레이트 전부 · nexa-ui |
| `nsql` | exe(CLI) | run/shell/export/conn/cat/config — GUI와 같은 코어 | 정적 |
| `nsql_driver_<id>.{dll,so,dylib}` | **확장 cdylib**(D-350 · C ABI v2 · [22 §0-1](22-driver-extensions.md)) | 지연 dlopen · SxS `drivers/<id>/<ver>/` · 접속 시 자동 설치 · 오프라인 번들 | 정적 + 그 드라이버의 공유 lib · (이력 원안 = exe 드라이버 프로세스 · stdio JSON-RPC) |
| `nexa-license-tool` | exe(발급기 · 비공개 저장소) | 배포판에 **포함하지 않음** | — |
| Oracle Instant Client | 공유 lib(`oci.dll`·`libclntsh.dylib`·`libclntsh.so`) | 사용자 설치(D-1 재배포 조건) 또는 드라이버 확장이 내려받음 · **설치본에 동봉 안 함** | 런타임 dlopen(ODPI-C) |
| 폰트·아이콘·문법 패키지 | 자원 | `Packages/*.nexa-syntax` · 아이콘(`packaging/branding` SSOT) · 한글 폴백 폰트는 OS 폰트 우선(14) | 파일 |

Rust 크레이트를 **동적 라이브러리(cdylib)** 로 나누지 않는 이유: Rust ABI 불안정 · 두 exe가 같은 코어를 정적으로 가져도 합계 수 MB · 갱신은 설치본 단위. "공유 라이브러리 분리"는 **OS 런타임·드라이버 계층**에 적용한다.


**★ 10-25 D-362** = Linux/macOS ODBC = unixODBC(LGPL-2.1) **정적 동봉** → THIRD-PARTY-NOTICES에 unixODBC 고지 필요(`scripts/third-party-notices.py` 표 · 소스 = 공개 저장소로 LGPL §6 충족) · 확장 ODBC 패키지(`drivers/odbc/<ver>/`)의 LICENSE에도 같은 고지.

**ODBC(10-22 · 136차 · D-345 · 수정 8091f8c)** = **Windows만** 내장(OS 인박스 `odbc32` · 사용자는 벤더 ODBC 드라이버와 DSN만 설치) · **macOS/Linux = ODBC 없음**(빈 스텁 · unixODBC 동봉·의존 없음 → deb/rpm `Depends`·cask·THIRD-PARTY-NOTICES 변경 없음) · 근거 = unixODBC LGPL-2.1(정적 동봉 요건) + 동적 링크 런타임 의존 · mac/Linux 길 = D-346 후보(확장 cdylib 또는 패키지 의존) · ★ **D-362(10-25)로 대체** = 확장 ODBC는 Linux/macOS도 unixODBC **정적 동봉**(설치본 의존 없음 · [121 §0](121-database-support-priority.md)). ★ **11-21 정정(전수조사)**: "Windows 전용 · macOS/Linux 미지원(D-346 후보)"은 낡음 — 10-23 3a9f127로 ODBC 전 OS · D-362(10-25) = Linux/macOS는 확장 드라이버 + unixODBC 정적 동봉(사용자는 벤더 ODBC 드라이버만 설치) · D-350 전 드라이버 cdylib 확장 · [journal 11-21 §18](journal/2026-11-21.md)

---

## 2. 레이아웃(3-OS)

```
Windows  %ProgramFiles%\Nexa SQL\
           nexa-sql.exe · nsql.exe · lib\ (향후 공유 dll) · Packages\ · LICENSE · THIRD-PARTY-NOTICES
           (드라이버 확장 = %LOCALAPPDATA%\nexa-sql\drivers\<id>\<ver>\ — 사용자 단위 · [22])
macOS    /Applications/Nexa SQL.app/
           Contents/Info.plist · Contents/MacOS/nexa-sql (GUI) · Contents/MacOS/nsql (CLI · 심볼릭 링크 /usr/local/bin/nsql는 설치 후 스크립트)
           Contents/Frameworks/ (공유 dylib · @rpath) · Contents/Resources/ (Packages · icon.icns · 폰트 폴백)
           설정/프로필 = ~/Library/Application Support/nexa-sql/ · 로그 = ~/Library/Logs/nexa-sql/
Linux    /usr/bin/nexa-sql · /usr/bin/nsql · /usr/lib/nexa-sql/ (공유 so) · /usr/share/nexa-sql/Packages/ · /usr/share/applications/nexa-sql.desktop · hicolor 아이콘
```

**macOS 특징 반영**(일관성의 핵심):

| 항목 | 방침 |
|---|---|
| 번들 | GUI는 반드시 `.app`(Info.plist · `CFBundleIdentifier com.sosomlab.nexa-sql` · `LSMinimumSystemVersion` · Retina `NSHighResolutionCapable`) · CLI는 번들 안 `Contents/MacOS/nsql` + `/usr/local/bin` 링크(Homebrew cask 관례) |
| 아키텍처 | **Universal 2**(arm64 + x86_64 `lipo`) 단일 번들 — Instant Client는 아키텍처별(사용자 설치 · [journal 09-13 mac](journal/2026-09-13.md) 규칙 `~/Oracle/instantclient`) |
| 공유 lib | `Contents/Frameworks/` + `@rpath` · 외부 lib 경로는 `NSQL_ORACLE_CLIENT_DIR`/기본 탐색(`~/lib` 심볼릭 링크 관행) |
| 서명·공증 | codesign(Developer ID) + notarytool + stapler는 **파이프라인 단계로 자리만**(DR-20 · 별도 요청 시 키 투입) · 미서명 빌드는 Gatekeeper 안내 문서 |
| 설치 형식 | **`.pkg`**(설치본 원칙 · 스크립트로 CLI 링크) + 편의용 `.dmg`(drag-to-Applications)도 같은 번들에서 생성 · Homebrew cask(nexa-clip `packaging/homebrew` 이식) |
| 데이터 | `~/Library/Application Support/nexa-sql/` · 로그 `~/Library/Logs/` · 캐시 `~/Library/Caches/` — Windows/Linux의 같은 역할 폴더와 1:1 |
| 창·메뉴 | 메뉴바는 앱 내 그리기(nexa-ui · 3-OS 동일) · ⌘ 단축키는 키맵 표의 mac 열(09-15 keymap) |

**Windows**: MSI(WiX) 또는 NSIS — 설치본 원칙상 **MSI 권장**(관리자 배포·조용한 설치 `msiexec /qn` · 기업 환경) + winget/choco 매니페스트(nexa-clip `packaging/winget`·`choco` 이식). 파일 연결 `.sql`은 선택 설치 옵션.
**Linux**: `.deb` + `.rpm`(**둘 다 배포에 포함** · 사용자 10-05) + AppImage 없음(포터블 성격) — 저장소 = **pkg.sosomlab.com**(`SosomLab/linux-repo` · 서명된 APT + RPM(dnf) · 패키지 파일은 싣지 않고 이 저장소의 Release 자산으로 302 · 최신 정식 릴리스 하나만 · §5-5).

---

### 2-4. 파일 확장자 연결(3-OS · 10-15 사용자 "default.nsql-project 확장자 등록 · 윈도우 .sql 연결 미동작 · 전체 점검")

| OS | `.sql` | `.nsql-project`(고유 형식) | 반영 · 한계 |
|---|---|---|---|
| Windows(MSI `nexa-sql.wxs` Feature `SqlAssoc`) | "다음으로 열기" **후보만**(`HKCR\.sql\OpenWithProgids` → ProgId `NexaSQL.sql` · 기본 앱을 뺏지 않는다 D-49) | **기본 처리기**(`HKCR\.nsql-project` 기본값 = `NexaSQL.project` · Content Type `application/x-nexa-sql-project`) | + `Applications\nexa-sql.exe`(열기 대화상자 목록 · `SupportedTypes`) + Default Programs(`Capabilities` · `RegisteredApplications`) = 설정 ▸ 기본 앱 · 키는 제거 때 삭제 · ★ **종전 결함** = Feature `Level=2`(기본 꺼짐 · UI 기능 트리에서 "사용 안 함" · `/qn`·winget·choco 조용한 설치는 아예 미설치)라 **아무것도 등록되지 않던 것** → `Level=1`(기본 켬 · 후보 등록은 안전) · 실기 = 다음 MSI 설치 뒤 `.sql` 우클릭 ▸ 다른 앱 선택 · `.nsql-project` 더블클릭(T-353) |
| macOS(`Info.plist`) | `CFBundleDocumentTypes` Alternate(후보) | `UTExportedTypeDeclarations` `com.sosomlab.nexa-sql.project`(Owner) | ✅ **T-352**(130차 mac · 10-16) = nexa-sys `open_files`(winit 앱 델리게이트에 `application:openFiles:` 덧붙임 · 경로 큐 + `replyToOpenOrPrint:`) → nexa-sql `open_os_path`(드롭·Finder·훅 한 길) · `pump_os_open_files` · 실제 LaunchServices 경로 확인(임시 번들 `open -a` · 떠 있는 인스턴스에 두 번째 파일 = 같은 인스턴스) · 시험 자산 `scripts/mac-openfiles-e2e.sh` |
| Linux(deb·rpm) | shared-mime-info의 `application/sql`(재정의 없음) | `packaging/linux/nexa-sql.xml` → `/usr/share/mime/packages/` + `update-mime-database`(postinst/%post · 제거도) | `.desktop` = `Exec=nexa-sql %F` + `MimeType=application/sql;application/x-nexa-sql-project;` · 개발 PC = `scripts/install-desktop-linux.sh`(사용자 영역 mime) · 파일 관리자 "다른 앱으로 열기"/기본 앱 = DE 몫 |

**검증(10-15)** = WiX 5.0.2 로컬 빌드 ✓(`packaging/windows/build-msi.ps1 -SkipBuild -Version <ver>`) + MSI `Registry` 표 30행 · `Feature` SqlAssoc Level 1(python `msilib` 조회 · 예약어 `Key`는 역따옴표) · Info.plist = `plistlib` 파싱 · mime XML 파싱. 설치 실기 = T-353.

앱 쪽(3-OS 공통) = 인자 `split_file_args`(`.nsql-project` = 프로젝트 · 존재하는 파일 = 열기 · 폴더 = 작업 폴더) · 창에 끌어 놓은 파일(`WindowEvent::DroppedFile`)도 **같은 규칙**(10-15 ⑥ · 종전 = `.nsql-project`가 글 파일로 열림) · 다중 인스턴스 시작 모드라 이미 떠 있어도 새 인스턴스로 연다(09-22).

## 3. 파이프라인(T-72)

> ★ **10-23 D-352 릴리스 변형** = 기본 **lite만**(드라이버 없는 설치본 · 채널 brew · apt/dnf · winget/choco 게시) · **full**(모든 드라이버 내장 · DuckDB 제외 · +≈5 MB)은 workflow_dispatch `full_variant=true` 또는 저장소 변수 `RELEASE_FULL=true`일 때만 → 이름 꼬리 `-full`(확장자 앞 · `nexa-sql-<ver>-windows-x64-full.msi`) · **Release 자산에만**(채널 워크플로 정확 이름·패턴에 안 걸림) · 노트 full 절 = 자산 있을 때만 · 매트릭스 = OS × 변형(meta `variants`).
> 검증(10-23 · journal §36) = dispatch `full_variant=true` 2차 ✓(자산 11 · full = +4.1 MB msi ~ +11.1 MB dmg) · 수동 실행 초안 태그 = `v<Cargo 버전>-dev.<sha>`(a7e29db) · full의 ODBC = Windows만 내장 · macOS/Linux full = `drivers-builtin-no-odbc` · Windows 임포트 게이트 화이트리스트에 `odbc32.dll`(인박스).

| 단계 | 내용 | 원천 |
|---|---|---|
| build ✅ | `packaging/macos/build-app.sh`(두 타깃 `--locked` + lipo) · `windows/build-msi.ps1` · `linux/build-deb.sh` — 로컬·CI 같은 스크립트 | nexa-clip 이식 |
| assemble ✅ | `packaging/lib.sh stage_common`(LICENSE 2종·README·THIRD-PARTY-NOTICES·`Packages/`) · 아이콘 = branding SSOT(iconutil / `.rc`+build.rs / hicolor 8종) | `packaging/<os>/` |
| package ✅ | MSI(WiX v4 `nexa-sql.wxs` · UpgradeCode 고정 · PathEnv/SqlAssoc Feature) · pkg(pkgbuild+productbuild · postinstall 링크 = DR-32)+dmg · deb(dpkg-deb)/rpm(spec · 같은 스테이징) | 맥 실기 pkg/dmg · MSI/deb/rpm은 CI |
| sign 📐 | 자리만 — `MACOS_SIGN_IDENTITY`/`MACOS_INSTALLER_IDENTITY`/`MACOS_NOTARY_PROFILE` · `WINDOWS_SIGN_PFX(_PASSWORD)`/`WINDOWS_SIGN_THUMBPRINT` 없으면 unsigned | DR-20 |
| verify ✅(CI) | release.yml 스모크 = 실제 설치 → `nsql --version`·`nexa-sql --smoke` → 제거(uninstall.sh / msiexec /x / dpkg -r) → 잔여 0 · rpm은 목록만 | — |
| publish ✅ 초안(v0.1.0 첫 공개 09-28 · v0.1.2 09-30 · v0.1.3 10-02 · v0.1.4 10-04 · ★ **v0.2.8 10-23 = lite 첫 배포**(D-350·D-352 · 드라이버 없는 설치본 · msi 10.8 MB) · **v0.2.9 10-23**(패치 · lite · msi 10.9 MB) · ★ **v0.3.0 10-26**(마이너 · lite · msi 11.0 MB · Db2·ClickHouse · drivers-v0.1.6 · Chocolatey 다시 제출 = CHOCO_PUSH true · winget 안 냄) · ★ **v0.3.1 10-27**(패치 · lite · msi 11.0 MB · 확장 드라이버 서버 커서 이어 받기 · drivers-v0.1.7 · Chocolatey 제출 = 0.3.0과 함께 검수 대기 · winget 안 냄) — 공개 = `gh release edit <태그> --draft=false --latest`) | `sha256sums.txt` + GitHub Release **초안**(`gh release create --draft`) → 확인 뒤 공개 | [22 §4](22-driver-extensions.md) |
| homebrew ✅(09-28) | 릴리스 **공개**(published) 때 `homebrew.yml`: dmg 해시로 Cask(`packaging/homebrew/nexa-sql.rb`) 채움 → `kiros33/homebrew-tap` 반영(`TAP_TOKEN`) → macOS 러너에서 `brew install --cask` → `nsql --version`·`--smoke` → 제거 · 사전 릴리스(`-`)는 건너뜀 | 사용자 09-28 "brew만" — **winget·choco 채널은 두지 않는다**(다른 저장소의 오류·조치 기록 = §5) · v0.1.4 = 37179733964 ✓(탭 41ea3ae · 10-04) |
| linux-repo ✅(10-05 워크플로 작성 · ✅ 10-23 v0.2.8 pkg.sosomlab.com 반영 확인(사용자)) | 릴리스 **공개**(published) 때 `linux-repo.yml`(`homebrew.yml`과 같은 시점 · 초안에서는 안 돎 · 사전 릴리스 건너뜀 · 수동 실행 = tag 입력): 자산 확인(`.deb` 없으면 실패 · `.rpm` 없으면 경고) → `SosomLab/linux-repo`에 `repository_dispatch`(`app-released` · app/tag/repo/run_url) → linux-repo `publish`(색인 생성 · GPG 서명) → Cloudflare Pages(pkg.sosomlab.com) · 시크릿 `LINUX_REPO_DISPATCH_TOKEN`이 없으면 알림만(linux-repo 하루 1회 정기 실행이 반영) | 사용자 10-05 "rpm 배포 포함" · "linux-repo 저장소 기준 배포에 포함" · §5-5 |

---

## 4. 결정 · 작업

| # | 결정 |
|---|---|
| **DR-27** | **배포 = 설치본만**(MSI · pkg/dmg · deb/rpm) · 포터블 없음 · 목적별 exe(GUI `nexa-sql` · CLI `nsql` · 드라이버 프로세스) · Rust 코어는 정적 · OS 런타임/드라이버 lib은 공유 lib 별도 위치 · macOS `.app`+Universal 2+`.pkg` · 사용자 데이터는 OS 사용자 폴더 |
| ~~D-49~~ | → **DR-32** = MSI(WiX v4) · 09-16 |
| ~~D-50~~ | → **DR-32** = pkg postinstall `/usr/local/bin/nsql` 링크 · 09-16 |

| ID | 항목 | 의존 |
|---|---|---|
| **T-72** | 배포 파이프라인 — `packaging/{windows,macos,linux}` 스테이징·패키징 스크립트(nexa-clip 이식) · CI `release.yml`(태그 → 3-OS 산출물 · sha256) · `--smoke` 검증 · 제거 검증 | T-62 T-10 D-49 D-50 |
| T-62 | 아이콘 배포(.rc · .icns · .desktop) | — |

## 5. 형제 저장소의 winget·Chocolatey·Homebrew 오류·조치(09-28 수집 · 사용자 "빌드 구성·배포에 참고")

대상 = nexa-beep · nexa-clip · sosomlab-nexa-viewer(마크다운 뷰어) · nexa-dir2 · nexa-shortcut · nexa-coffee (+ 보조 nexa-memkeeper). 출처는 각 저장소 `docs/journal`·`packaging/README.md`·워크플로. **지금 nexa-sql 채널 = brew만**(사용자 09-28) — winget·choco는 열 때 §5-3을 체크리스트로 쓴다. 이들 저장소에 **MSI를 winget·choco에 낸 사례는 없다**(NSIS·Inno·포터블) — MSI 항목은 일반 지식.

### 5-1. v0.1.0 전에 이미 반영한 것

| 교훈(증상 → 원인) | 출처 | nexa-sql 조치 |
|---|---|---|
| winget 자동 검증 `STATUS_DLL_NOT_FOUND`(0xC0000135) → Rust MSVC 기본 = 동적 CRT → `vcruntime140.dll`(인박스 아님) · CI 러너·개발 PC에는 있어서 안 보임 | beep 09-17 · clip 09-14 | `.cargo/config.toml` 두 MSVC 타깃 `+crt-static` · **임포트 게이트** `scripts/check-imports.ps1`(beep 원본 · PE 헤더 직접)를 `build-msi.ps1` 안에(로컬·CI 공통) · 실측 = GUI 16 · CLI 9 DLL 전부 인박스 |
| env `RUSTFLAGS`가 config.toml의 target rustflags를 통째로 덮음 → CI 산출물만 동적 CRT | beep 09-17 · clip | 워크플로에 `RUSTFLAGS` 없음(유지) · 게이트가 실측으로 막음 |
| **버전 정보 공란** → Defender ML 오탐(`Wacatac`·`Tecabans`) · winget 검증 실패 · 작업 관리자에 내부 이름 | dir2 08-24(Inno 설치형 파일 버전 공란) · coffee 09-17(VERSIONINFO 없음) · memkeeper(FileDescription) | CLI `nsql.exe`가 바로 그 상태였다(ProductName·FileVersion·Company 전부 공란) → `crates/nsql-cli/build.rs` + `packaging/windows/nsql.rc` 신설 · 리소스 삽입 본체 = `packaging/windows/winres.rs`(GUI·CLI 공용 `include!`) · 버전 단일 원천 = Cargo.toml |
| 태그 ≠ Cargo 버전 → brew·설치 검증 실패 | beep 08-11 · clip meta 잡 | release.yml meta 잡이 대조(기존) · 워크스페이스 0.1.0 |
| Cask `verified:` deprecated · `license` 스탠자 미지원 · `depends_on macos: :mojave` 거부 · `brew audit` 경로 인자 불가 → `brew style` | coffee 09-13 · viewer · beep 08-11 | `packaging/homebrew/nexa-sql.rb` = `>= :big_sur` · `verified:`/`license` 없음 · 검증 = `ruby -c` + `brew style` + 실제 `brew install --cask` |
| 서명 없는 앱 + quarantine → SIGKILL(137)·앱 삭제(애드혹 서명으로도 못 넘음) | beep 08-11 · clip 08-11 | Cask `postflight` xattr 제거 + caveats에 공개(서명 = DR-20 별도) |
| `release: published`는 **GITHUB_TOKEN으로 만든/공개한 릴리스**에서 다른 워크플로를 트리거하지 않는다 | viewer | 공개는 사람(또는 사용자 토큰 `gh release edit --draft=false`)이 한다 → `homebrew.yml` 자동 · 자동 공개로 바꾸면 `workflow_call`로 직접 호출(beep·clip 구조) |
| 공개된 버전의 자산·태그를 다시 만들면 매니페스트 SHA가 깨진다 | beep · shortcut · dir2 · coffee | 규칙: **공개 뒤 고칠 것 = 새 버전**(v0.1.1 …) |

### 5-2. 버전·메타데이터 점검표(릴리스마다 · 사용자 09-28 "버전 정보가 비었거나 메타 정보를 부족하게")

| 자리 | 채울 것 | 지금 |
|---|---|---|
| Windows exe VERSIONINFO(모든 exe) | ProductName · ProductVersion · FileVersion · CompanyName · FileDescription · LegalCopyright · OriginalFilename(exe마다 다르게) · InternalName | ✅ `nexa-sql.rc` · `nsql.rc`(09-28) — 드라이버 프로세스 exe가 생기면 같은 `winres.rs`로 |
| MSI(ARP) | Manufacturer · ProductVersion(숫자 3단) · ARPURLINFOABOUT · ARPHELPLINK · ARPPRODUCTICON · UpgradeCode 고정 | ✅ `nexa-sql.wxs` · (선택) ARPCONTACT·ARPURLUPDATEINFO |
| macOS Info.plist | CFBundleVersion · CFBundleShortVersionString(빌드가 @VERSION@ 치환) · CFBundleIdentifier · NSHumanReadableCopyright · LSMinimumSystemVersion 11.0 | ✅ |
| Cask | version · sha256(워크플로가 실제 dmg로) · desc(영문 한 줄) · homepage · zap | ✅ |
| winget 매니페스트(10-05 v0.1.5 · `packaging/winget/`) | **글 필드 전부 영어**(Publisher · PackageName · ShortDescription · Description · Tags · ReleaseNotes · 기본 로캘 en-US · 사용자 10-04) · ManifestVersion 세 파일 동일(1.12.0) + 스키마 헤더 · Publisher · License · ShortDescription · ReleaseNotesUrl · **DisplayVersion은 PackageVersion과 같으면 넣지 않는다**(dir2 반려) · MSI면 InstallerType `wix`·Scope `machine`·UpgradeCode | ✅ `SosomLab.NexaSQL` · version/locale/installer 3종 · ManifestVersion 1.12.0 · 기본 로캘 en-US · 글 전부 영어 · DisplayVersion 없음 · InstallerType wix · Scope machine · x64 · ProductCode = 렌더 때 MSI에서 읽음 · UpgradeCode 고정 · ASCII 밖 글자 0(렌더 게이트) |
| Linux deb `control` · rpm `.spec`(10-10) | `Description`/`Summary`·`%description` **영어**(사용자 10-10) · Maintainer · Homepage · Depends/Recommends | ✅ 10-10 영어로 바꿈(종전 본문 한국어) |
| macOS pkg 환영문 · `postinstall` · `uninstall.sh`(10-10) | 사용자에게 보이는 글 전부 영어(welcome.txt heredoc · echo 출력) | ✅ 10-10 영어로 바꿈 |
| Cargo `description`(바이너리 크레이트 `nexa-sql` · `nsql-cli`) · THIRD-PARTY-NOTICES 머리글(10-10) | 영어 · `cargo metadata`/고지 생성 스크립트 리터럴 | ✅ 10-10 영어로 바꿈 · DBMS 로고 `NOTICE.md` 본문은 T-320 |
| 동봉·링크 기본 문서(README · LICENSE · 릴리스 노트) | README 영어 주판 + `README.ko.md` · LICENSE.md(영어) + `LICENSE.ko.md` ✅ · 릴리스 노트 영어 절 먼저 ✅ | ☐ README = T-320 ① |
| **점검 스크립트** `scripts/pkg-text-english-check.sh`(10-10) | 위 자리 전부에서 한글 줄 = 실패(주석 · `[ko]` 지역화 키 제외 · `--notices <파일>` = 생성한 고지 전체) · 릴리스 전 1회 | ✅ 10-10 · CI 배선은 T-320 ④ |
| choco nuspec(10-05 v0.1.5 · `packaging/choco/`) | **전부 영어**(title · summary · description · releaseNotes · tags · 스크립트 주석/출력 · VERIFICATION.txt · 사용자 10-04) · 영문 summary·description(이메일 금지 — dir2 반려) · `<copyright>`(beep·coffee 반려) · iconUrl = jsDelivr 태그 고정(raw.githubusercontent 불가) · owners=kiros33 / authors=SosomLab · 다운로드형이면 VERIFICATION.txt 없음 · tags 남용 금지 · ps1 = 영문 + UTF-8 BOM + `${var}:` | ✅ `nexa-sql.nuspec` 영어 · `<copyright>` · owners=`kiros33`(Chocolatey 계정) ≠ authors=`SosomLab`(CPMR0068 · dir2 교훈) · iconUrl = jsDelivr 태그 고정(`packaging/branding/nexa-sql-256.png`) · 설명에 이메일 없음 · `tools/chocolateyinstall.ps1`(msi · `/qn /norestart` · 성공 코드 0/3010/1641) · `chocolateyuninstall.ps1`(ProductCode) · ps1 = 영어(ASCII) + UTF-8 BOM(CPMR0010 지침) · 다운로드 전용 = VERIFICATION.txt 없음 |

### 5-3. winget·choco(10-05 v0.1.5부터 열림)

- ★ **winget · Chocolatey에 제출하는 내용은 전부 영어로 쓴다**(사용자 10-04 "choco, winget에 제출하는 내용은 모두 영어로") — 범위 = 외부 저장소·검수자에게 나가는 모든 글: winget 매니페스트 3종의 글 필드(Publisher · PackageName · ShortDescription · Description · Tags · ReleaseNotes · 기본 로캘 en-US) · winget-pkgs PR 제목·본문·코멘트(CLA 동의 · 검수자 답변 포함) · Chocolatey nuspec(title · summary · description · releaseNotes · tags) · 패키지 안 스크립트 주석/출력 · VERIFICATION.txt · moderator와 주고받는 코멘트·메일 초안. 제출물이 가리키는 문서(ReleaseNotesUrl · 프로젝트/라이선스 URL)가 한국어뿐이면 **영어 판(또는 영어 절)을 먼저** 마련한다 — 지금 GitHub 릴리스 노트는 한국어 형식이라 채널을 열 때 영어 병기/전환이 선행 과제(TODO T-279). 한글·이메일 주소를 제출물에 넣지 않는다(형제 저장소 반려 사례와 같은 줄). 이 규칙은 "모든 답은 한글로"(사용자와의 대화 · 저장소 내부 문서)와 충돌하지 않는다 — 대상이 외부 패키지 저장소일 때만 영어 · 사용자에게 보고할 때는 제출한 영어 원문 + 한글 요약.

- **winget**: 첫 등록 = `wingetcreate submit <렌더 폴더>`/komac(`update`·winget-releaser는 등록된 패키지만) · `kiros33/winget-pkgs` 포크 재사용 · PAT = classic `repo`+`workflow`(포크 동기화 422) · CLA 동의 코멘트 뒤 그 PR에 push 금지 · 판정은 체크 아이콘이 아니라 **라벨**(`Azure-Pipeline-Passed`·`Validation-Completed`) · `winget validate` exit 40 = 경고 처리 · 검수 중 새 버전 PR 금지(guard 잡 `gh pr list --author`) · 첫 등록 13~18일 · 후속 40분~2시간. · ★ **11-03 스키마 1.28.0**(검수 자동화 "1.12.0 폐지 예고" → 템플릿 `packaging/winget/*.yaml` 1.28.0 · PR #447007은 **기존 PR 갱신**(포크 브랜치 3파일 ManifestVersion+스키마 헤더만 · CRLF 복원 커밋 · 영어 코멘트) · 머지 뒤 `WINGET_PUBLISH=true`(사용자 확인) → 0.5.0 갱신 PR 자동 · [journal 11-03 §6](journal/2026-11-03.md))
- **choco**: 미승인 버전이 걸려 있으면 새 버전 push = **403** → 같은 버전으로 재제출만 가능 · 승인 판정 = OData `IsApproved=true`(미승인도 목록에 나온다) · ⚠ **10-27 관찰(T-435)** = 검수 대기 판(0.3.0 · 0.3.1)은 `FindPackagesById()` 목록에 **나오지 않았고**(승인분 0.2.7 · 0.1.5만) · 대기 중 새 버전(0.3.1) push도 **403 없이 접수**됐다(두 판 동시 대기) — 위 403·목록 전제는 깨졌으니 guard 재설계(T-435) 전까지 "대기 중 제출 여부"는 사람이 본다 · 사람 검수 코멘트는 메일·페이지로만(API 없음) — 세션마다 `Reviewed:` 날짜 확인 · 재제출은 빌드 없이 자산 해시만으로(dir2 `resubmit-chocolatey.yml`) · MSI = `fileType='msi'` · `silentArgs='/qn /norestart'` · `validExitCodes=@(0,3010,1641)` · 첫 등록 27~44일.
- **공통**: 스위치 = 변수(`WINGET_PUBLISH`/`CHOCO_PUSH` · 처음 기본 false → **11-09 D-471부터 기본 true** · 진행 중인 채널만 guard가 건너뜀) × 시크릿 이중 게이트 · 꺼져 있어도 매니페스트·nupkg는 만들어 아티팩트로 · 치환 지점 = `render-manifests.sh` 하나(남은 `@X@` = 실패) · 시크릿은 유무·스코프만 출력.
- **복사할 원본**: nexa-coffee `publish-windows-packages.yml`(가장 성숙 — channels·force·IsApproved·exit 40·포크 동기화·재시도) + `packaging/winget/*.yaml` · nexa-beep `packaging/`(render · winget/choco 템플릿 · README) · nexa-dir2 `resubmit-chocolatey.yml`·`packaging/av-false-positive.md`(오탐 신고).

**구현(10-05 v0.1.5 · 개발 세션 · 형제 저장소 교훈 점검표 = `target/dist-lessons.md` 기준)**:
- 파일: `packaging/winget/{version,locale,installer}.yaml` · `packaging/choco/nexa-sql.nuspec` + `tools/chocolateyinstall.ps1` · `tools/chocolateyuninstall.ps1` · `packaging/render-manifests.ps1`(**유일한 치환 지점** · SHA-256 + MSI ProductCode(COM으로 MSI에서 읽음) · 남은 `@X@` **또는 ASCII 밖 글자**가 있으면 실패 · `.ps1`만 UTF-8 BOM으로 씀) · `.github/workflows/publish-windows-packages.yml`(nexa-coffee 이식).
- 트리거: 릴리스 **공개**(published) · 수동 dispatch(`tag` · `force` · `channels`). 사전 릴리스(`-`)는 건너뜀.
- guard: 저장소 변수(`WINGET_PUBLISH` · `CHOCO_PUSH` = true) × 시크릿(`WINGET_TOKEN` · `CHOCO_API_KEY`) 이중 게이트 · winget = 같은 패키지의 **열린 PR이 있으면 건너뜀** · choco = 직전 버전이 OData `IsApproved=true`가 아니면 건너뜀(미승인 중 새 버전 push = 403 · ⚠ 10-27 전제 깨짐 = OData는 승인분만 보여 대기 중 판을 "마지막 제출"로 못 본다 · 대기 중에도 새 버전 접수됨 · T-435) · 포크 동기화(`merge-upstream`) · `winget validate` exit 40 = 경고 · 제출 재시도 3.
- 릴리스 노트: `release.yml`이 **영어 절을 먼저**(설치 표 · winget/choco/brew/pkg 명령) 쓰고 한국어를 뒤에 둔다 → 매니페스트 ReleaseNotesUrl이 가리켜도 영어가 먼저 보임.
- **첫 제출 절차**: winget = 열린 PR이 없으므로 공개 때 자동 · choco = 제출한 적이 없어 "직전 버전 미승인"으로 자동 건너뜀 → 공개 뒤 **`publish-windows-packages`를 수동 1회 `tag=v0.1.5 channels=choco force=true`**(개발 세션). 이후 버전은 직전이 승인되면 자동.
- 기대치(형제 저장소 실측): 신규 패키지 첫 검수 = winget `Policy-Test-1.2`·바이러스 스캔 Flag 등으로 **수일~44일** · choco 첫 승인 뒤 후속 버전 38시간~6일 · winget 후속 약 40분. 검수 중엔 다음 버전 자동 건너뜀. choco 상태는 패키지 페이지 문구·댓글 전문으로 본다("Waiting for Maintainer" = 우리 차례).
- 로컬 검증: 0.1.4 MSI(개발 세션) · 0.1.5 MSI(협업 세션 V2) 렌더 → `winget validate` · `choco pack` = journal 10-05 §33.
- **자동 제출이 안 될 때**(v0.1.5 실측 · journal 10-05 §34): ① guard 로그에 "건너뜀" = 저장소 변수 `WINGET_PUBLISH`·`CHOCO_PUSH`가 **이 저장소에** 있는지(`gh variable list -R SosomLab/nexa-sql` — 다른 저장소 출력과 섞지 않는다) ② winget 잡 실패 + `Manifest validation succeeded with warnings` = HRESULT **-1978335192(0x8A150028)** · 러너 winget이 1.12.0 스키마 헤더를 모르는 경고 → 경고 분기는 `$global:LASTEXITCODE = 0; exit 0`(pwsh 단계는 마지막 `$LASTEXITCODE`가 0이 아니면 실패) ③ choco 첫 제출 = 수동 `channels=choco force=true` · winget 재제출 = `channels=winget force=true`(반대 채널 중복 제출 방지).
- **v0.1.5 결과**: Homebrew 탭 `780e053` · pkg.sosomlab.com nexa-sql 0.1.5(APT·RPM) · choco 0.1.5 push(Pending) · winget PR #447007(OPEN).
- ★ **winget PR #447007 = 11-04 0.5.0으로 갱신**(사용자 결정 · 새 PR 금지 = 중복 닫힘·순번 상실): 포크 브랜치 `SosomLab.NexaSQL-0.1.5-…`에 한 커밋(0.5.0 매니페스트 3 · 0.1.5 제거 · 값 = `render-manifests.ps1`이 릴리스 MSI에서 읽음) · 제목·댓글 영어 · 검증 재실행 → `New-Package` 모더레이터 승인 대기 · 승인 뒤 후속 버전은 `WINGET_PUBLISH` true로 자동 PR(기존 패키지 갱신 = 사람 승인 없이 봇 병합이 보통) · [journal 11-04 §13](journal/2026-11-04.md).
- **v0.1.6 = winget·choco 제외**(사용자 10-08 "winget/choco는 제외하고 게시"): 저장소 변수 `WINGET_PUBLISH` · `CHOCO_PUSH` = **false** → publish-windows-packages guard가 두 잡을 건너뜀(로그 `vars.WINGET_PUBLISH='false'` · 제출 0) · **다시 열 때 = 두 변수를 true**(그 뒤 릴리스부터 자동 · 이미 공개한 판은 `workflow_dispatch`) · 결과 = Homebrew 탭 `c3c237e` · pkg.sosomlab.com nexa-sql 0.1.6(APT · RPM · 시크릿 없어 linux-repo `publish` 수동) · winget PR #447007 OPEN · choco 0.1.5 Pending 그대로(journal 10-07 §23).
- **v0.1.7 = winget·choco 제외 유지**(10-09 · 릴리스 전 사용자에게 물음 · 답 없음 → 지난 값 false 유지): 공개 2026-10-09T10:27:14Z · release.yml 37916372262 · publish-windows-packages 37917691879 ✓ = guard `vars.WINGET_PUBLISH='false'`·`vars.CHOCO_PUSH='false'` → 제출 0 · Homebrew 탭 b194d49 · pkg.sosomlab.com 0.1.7 = 시크릿 `LINUX_REPO_DISPATCH_TOKEN`으로 **자동 publish**(37917702449 · 수동 실행 불필요) · 자세히 = [journal 10-07 §30](journal/2026-10-07.md).
- **v0.1.8 = winget·choco 제외 유지**(10-09 밤 · 패치 · 릴리스 전 사용자에게 다시 물음 · 답 없음 → false 유지): 공개 2026-10-09T13:41:03Z · release.yml 37936923843 · Homebrew 탭 73db4d6 · pkg.sosomlab.com APT·RPM 0.1.8(자동 publish 37938610072) · publish-windows-packages 37938597868 = guard 건너뜀 · 자세히 = [journal 10-07 §32](journal/2026-10-07.md).
- **v0.1.9**(10-10 저녁 · 117~118차 · 사용자 "새 버전 릴리즈, 게시, push"): winget·choco 변수 = **false 유지**(사용자에게 물음 · 답 없음) · 태그 f856b1a · 노트 합성 `scripts/release-notes-merge.py` · 공개 **2026-10-10T13:28:59Z**(Latest) · release.yml 38055032146 ✓(자산 6) · Homebrew 탭 48a202b · pkg.sosomlab.com APT·RPM 0.1.9(자동 publish 38055885433) · publish-windows-packages 38055878909 = guard false → 제출 0 · [journal 10-10 §8](journal/2026-10-10.md).
- **v0.2.0**(10-14 · 119~124차 · 사용자 "새 버전으로 릴리즈 · 패키지 게시 진행" · Oracle 기본 드라이버 Thin = 마이너): winget·choco 변수 = **false 유지**(사용자 확인) · 태그 b8e16c5 · 노트 합성 `release-notes-merge.py 0.2.0`(145줄 · cp949 콘솔 utf-8 보정) · 공개 **2026-10-14T01:57:36Z**(Latest) · release.yml 38497086717 ✓(자산 6 · v0.1.9 대비 +2.0~7.8 MB = Thin 드라이버·TLS) · Homebrew 탭 ba12116(homebrew.yml 38498498242) · pkg.sosomlab.com APT·RPM 0.2.0(자동 publish 38498507847) · publish-windows-packages 38498498240 = guard false → 제출 0 · winget PR #447007(0.1.5) 모더레이터 대기 · choco 0.1.5 Approved(`CHOCO_PUSH=true`면 다음 릴리스부터 자동) · [journal 10-14 §3](journal/2026-10-14.md).
- **v0.2.1**(10-15 오후 · 126~127차 + 시험 훅 수정 · 사용자 "0.2.1 버전 배포가 안되어 있음" · 패치): winget·choco 변수 = **false 유지**(지난 값 · 사용자 미답) · 태그 96f591a · V3 제품 결함 0 · 노트 합성 `release-notes-merge.py 0.2.1` 103줄 · 공개 **2026-10-15T04:38:37Z** · release.yml 38681359456 · Homebrew 탭 e503046 · pkg.sosomlab.com 0.2.1 자동(publish 38682546749) · publish-windows-packages 38682538861 = guard false → 제출 0 · [journal 10-15 §3](journal/2026-10-15.md).
- **v0.2.2**(10-16 저녁 · 128~129차 객체 찾기 창 · 운영 보류 커밋 · T-362 · 65 · 사용자 "버그 수정된 버전으로 버전 올려서 배포" · 패치): 배포 전 V3 = 제품 결함 0 · dc8e202 · release 38887896872 ✓ · 공개 2026-10-16T10:46:20Z · Homebrew 7d9fd36 · pkg.sosomlab.com 0.2.2 자동 · winget·choco 변수 **false 유지**(제출 0 · 둘 다 skipped) · 자산 +0.1~0.3 MB.
- **v0.2.3**(10-17 오전 · 130차 mac = T-366 IC 19.x SERVEROUTPUT 폴백 · D-310 키맵 · T-352 Finder 파일 열기 · T-367 · 맥 클립보드 한글 · 사용자 "패치 버전 올리고 릴리즈 · 가능하면 패키지 게시" · 패치): 배포 전 = **축소판**(그날 V3 1회 뒤 · 102 §5-7 = test 931/0 · 635/0 · clippy 0×2 · 영어 ✓) · cd0037e · release 38997057540 = publish 1차 **HTTP 408 업로드 시간 초과**(pkg 자산) → `gh run rerun --failed` ✓(공개 전 초안이라 재업로드 무해 · sha256sums = GitHub digest 5/5 일치) · 공개 2026-10-17T03:19:20Z · Homebrew 7a9b1e3 · pkg.sosomlab.com 0.2.3 자동(linux-repo 38998336431) · winget·choco 변수 **false 유지**(제출 0 · 둘 다 skipped) · 자산 +4~20 KB.
- **v0.2.4**(10-17 오후 · 130차 맥 객체 찾기 깜빡임 = IOSurface 표면 선택 · nexa-ui 213차 · 사용자 "치명적인 버그 수정 버전 · 새 버전 릴리즈 · 패키지 게시" · 패치): 배포 전 = 축소판(test 931/0 · 635/0 · clippy 0×2 · 영어 ✓) · b99d23c · release 39017162902 ✓(publish 한 번에) · digest 5/5 · 공개 2026-10-17T08:36:36Z · Homebrew d623e1e · pkg.sosomlab.com 0.2.4 자동(linux-repo 39018014778) · winget·choco 변수 **false 유지**(제출 0 · 둘 다 skipped) · 자산 ±3 KB.
- **v0.2.6**(10-20 저녁 · 132차 win = ★ T-372 구문 오류 오타 후보(D-311) · ★ D-312 Ctrl+클릭 다중 캐럿 기본 · ★ D-313 Ctrl 설정 분리 · 사용자 "새 버전 릴리즈" · 패치): 배포 전 = 축소판(그날 V3 뒤 · test 956/0 · nexa-ui 640/0 · clippy -D warnings 0×2 · 영어 ✓) · d6db282 · release 39402115634 ✓ · digest 5/5 · 노트 87줄(Behaviour change 고지 = Ctrl+클릭/우클릭 · 정정 3) · 공개 **2026-10-20T09:56:35Z** · Homebrew 탭 2ff68bc(homebrew.yml 39404354927) · pkg.sosomlab.com 0.2.6 자동(linux-repo signal 39404355158 → publish 39404370005 ✓) · publish-windows-packages 39404354940 = guard ✓ · winget PR skipped · choco push skipped(변수 false · 제출 0) · 자산 +16~41 KB · [journal 10-20 §4](journal/2026-10-20.md).
- **v0.2.7**(10-21 · 133차 Linux = ★ D-314 Linux 글자 보정 기본값 · 실효값 결함 · T-375 TTC 얼굴 이름 · T-376·T-377 CPU · T-378 Thin 안내 숨기기 · T-379 한정 이름 별칭 · 사용자 "새 버전 릴리즈" · 패치): 배포 전 풀 테스트 = **사용자 결정으로 생략**(근거 = 같은 날 V3 + 후속 V2·회귀) · 버전 2f15eff · ★ **Windows 채널 = choco 게시 · winget 제외**(사용자 "게시 상태 확인 후 판정" → 개발 판정: choco 0.1.5 IsApproved=true(10-05) → `CHOCO_PUSH=true` · winget = 첫 등록 PR #447007(0.1.5 New-Package · Validation-Completed · 모더레이터 대기) 열린 동안 제외 유지 · 새 PR 중복 금지) · 태그 v0.2.7 · release 39457098591 ✓ · 공개 2026-10-20T16:41:12Z · Latest · 자산 6 digest 5/5 · Homebrew 4664b53 · pkg.sosomlab.com 0.2.7 · **choco = 1차 guard skip(직전 태그 0.2.6 승인 기록 없음 = guard 기준이 "choco에 마지막으로 올린 버전"이 아님) → 수동 force 39459926186 push ✓(검수 대기)** · guard 기준 수정(마지막으로 올린 버전) · winget = 제외(PR #447007 대기) · journal 10-21 §1
- **v0.2.5**(10-20 새벽 · 130차 T-369·T-370 + 131차 win = 끊김 헤더 2단 · Ctrl+F·찾기 규칙 묶음 · 열 모드 Home/End(nexa-ui 218) · ★ T-371 오류 위치 캐럿 · nexa-ui 215 콤보 폭 · 사용자 "새 버전 릴리즈 · 패키지 게시" · 패치): 배포 전 = 축소판(그날 V3 1회 뒤 · test 942/0 · nexa-ui 640/0 · clippy -D warnings 0×2 · 영어 ✓) + 태그 전 V1(nexa-ui 원격의 다른 세션 커밋 ca2b0dd(알파 채우기 가속)가 rebase로 릴리스에 포함 → Debug 재빌드·캡처 2·nexa-ctl/gfx 488/0 = 이상 없음) · be9057c · release 39285826040 ✓(publish 한 번에) · digest 5/5 · 공개 **2026-10-19T16:45:41Z** · Homebrew 탭 2ff8b0a(homebrew.yml 39288174488) · pkg.sosomlab.com 0.2.5 자동(linux-repo signal 39288174382 → publish 39288192028 ✓) · publish-windows-packages 39288174464 = guard ✓ · winget 매니페스트 생성·검증 ✓ → PR skipped · choco pack ✓ → push skipped(변수 **false 유지** · 제출 0) · 자산 +12~46 KB · [journal 10-19 §1-6](journal/2026-10-19.md).

- ★ **릴리스마다 확인(사용자 10-08 "winget·choco 재개 = 배포 시마다 확인 필요")**: 릴리스 **전에** 저장소 변수 `WINGET_PUBLISH` · `CHOCO_PUSH` 값을 사용자에게 묻는다(`gh variable list` · 기본 = 지난 릴리스 값 유지 · 당시 = false · ⚠ 옛 전제 = 아래 11-09 D-471로 대체 · 지금 = 둘 다 true) · 답에 따라 true/false로 맞춘 뒤 태그 · 릴리스 노트·journal에 "winget·choco = 게시/제외" 한 줄.
- ★ **11-09 갱신(D-471 · 사용자)** = 배포 flag(`CHOCO_PUSH` · `WINGET_PUBLISH`)는 **기본 true 유지** · 배포 때 기존 게시 상태를 확인해 이미 등록·진행 중이면 **그 채널만 제외**(= 현행 guard 동작 · winget = 같은 패키지 열린 PR이 있으면 건너뜀 · choco = 직전 버전 미승인·대기 중 제출이 있으면 건너뜀 · 코드 변경 없음) → 릴리스 전 질문은 `RELEASE_FULL`·버전만 · 위 10-08 "릴리스마다 확인"의 플래그 부분을 대체 · [10 D-471](10-decision-record.md) · [journal 11-09 §2](journal/2026-11-09.md).
- **v0.7.1(11-09) · v0.7.2(11-10) = D-471 적용** — 두 번 모두 choco 제출(직전 판 승인됨 · 검수 대기) · winget 건너뜀(PR #447007 0.5.0 검수 대기) · 다음 확인점 = #447007 머지 뒤 guard가 winget을 자동 제출하는지 · [journal 11-10 §4](journal/2026-11-10.md).
- **v0.8.0(11-14) = winget 자동 갱신 첫 성공 · choco 제출** — guard winget 제출 true(#447007 0.5.0이 11-13 병합된 뒤 열린 PR 없음) → **PR #480015** "SosomLab.NexaSQL version 0.8.0"(검수 대기) · choco guard "마지막으로 올린 0.7.2 승인됨 · 대기 중인 제출 없음 — 제출." → 0.8.0 push(검수 대기) · 위 줄의 확인점(#447007 머지 뒤 자동 제출) 해소 · [journal 11-14 §16](journal/2026-11-14.md).
- **v0.8.1(11-15) = winget 자동 제출 · choco 건너뜀** — guard winget 제출 true → **PR #480308**(병합 11-14 18:58Z) · choco = 0.8.0이 아직 "Pending automated review"(Scan Testing 대기)라 guard가 건너뜀(T-435 · nupkg 0.8.1 = 워크플로 아티팩트) → 0.8.0 승인 뒤 `channels=choco` 수동 dispatch · Homebrew 9f17d87 · pkg.sosomlab.com APT·RPM 0.8.1 ✓ · [journal 11-15 §6](journal/2026-11-15.md)
- **v0.8.2(11-16) = winget 자동 제출 · choco 제출** — guard winget 제출 true → **PR #480985**(병합 2026-11-15T18:25:16Z) · choco guard "마지막으로 올린 0.8.0 승인됨 · 대기 중인 제출 없음 — 제출." → 0.8.2 push(검수 대기 · 0.8.1은 choco에 올리지 않고 건너뜀 = 위 줄의 수동 dispatch 불필요) · 드라이버 `drivers-v0.1.13` 함께(먼저 · pre-release) · Homebrew 0a26b62 · pkg.sosomlab.com APT·RPM 0.8.2 ✓ · [journal 11-16 §8](journal/2026-11-16.md)
- **v0.9.0(11-20) = winget 자동 제출 · choco 제출** — guard winget 제출 true → **PR #484277**(검수 대기) · choco guard "마지막으로 올린 0.8.2 승인됨 · 대기 중인 제출 없음 — 제출." → 0.9.0 push(검수 대기) · 드라이버 `drivers-v0.1.14` 함께(먼저 · pre-release) · Homebrew f6c31a0 · pkg.sosomlab.com APT 0.9.0 ✓ · [journal 11-20 §3](journal/2026-11-20.md)
- **v0.11.0(12-01) = winget 자동 제출 · choco 제출 · 드라이버 릴리스 없음** — guard winget 제출 true → **PR #493319**(검수 대기) · choco guard "마지막으로 올린 0.10.2 승인됨 · 대기 중인 제출 없음 — 제출." → 0.11.0 제출(검수 대기) · pkg.sosomlab.com APT·RPM 0.11.0 ✓ · Homebrew b718580(macOS 러너 미배정 취소 → 재실행 ✓) · 설치본 v0.10.2 대비 +10.3~16.0 %(D-567 문구 실음) · [journal 12-01](journal/2026-12-01.md)
- **v0.11.1(12-02) = winget 자동 제출 · choco 제출 · 드라이버 릴리스 없음** — guard winget 제출 true → **PR #494211**(검수 대기 · 0.11.0 #493319 병합) · choco guard "마지막으로 올린 0.11.0 승인됨 · 대기 중인 제출 없음 — 제출." → 0.11.1 제출(검수 대기) · pkg.sosomlab.com repo.json·APT 0.11.1 ✓ · Homebrew f26426c · 설치본 v0.11.0 대비 +0.04~0.12 % · [journal 12-01 §9](journal/2026-12-01.md)

### 5-4. 남은 확인

- 정적 CRT로 링크한 Oracle 드라이버(ODPI-C · 런타임에 `oci.dll` 적재)의 **Windows 실서버 접속 확인** — SQLite·GUI 자체 점검(`--smoke`)은 ✓(09-28), 실서버는 사용자 PC에서.
- 서명(DR-20)이 없어 SmartScreen·Gatekeeper 경고는 남는다 — 무료 근본 해결은 Store(MSIX)뿐(dir2·viewer 조사).

> 10-04(맥 111차): DBMS 아이콘 PNG 173종(`include_bytes` · 자산 3.2 MB)을 GUI에 내장 → Release `nexa-sql`(aarch64 · 실제는 Homebrew rustc 빌드) 16,607,800 B · 전 기록 15.0 MB(10-02) 대비 **약 +0.8~0.9 MB 추정**(PNG 이미 압축 · SVG 13 제거분 상쇄 · 정밀 전 값 미측정) · `nsql` 8,008,152 B(변화 없음 · 아이콘은 GUI만) · [journal 10-04 §5](journal/2026-10-04.md).
> 10-04 후속(T-277): DBMS 아이콘 중 devicon(MIT) 27종의 MIT 고지와 상표 문구(`crates/nexa-sql/assets/dbms/NOTICE.md` §1·§2-1)를 **설치본(3-OS)에도 제3자 고지로 넣어야 한다** — 지금은 저장소의 NOTICE까지. 후보 = 설치본 안 `THIRD-PARTY-NOTICES` 파일 + 앱 도움말 ▸ 정보.
> 10-04 후속([journal 10-04 §22](journal/2026-10-04.md)): ① 설치본 `THIRD-PARTY-NOTICES.txt`에 DBMS 로고 고지(`crates/nexa-sql/assets/dbms/NOTICE.md` 전문 · `scripts/third-party-notices.py`) 포함 = T-277 설치본 항목 해소 ② `release.yml`이 형제 저장소(nexa-ui · nexa-license)를 **태그 생성 시각 이전의 main 커밋으로 고정**(`fetch-depth: 0` + 고정 단계 · 실패해도 빌드는 진행 · 고정 커밋을 로그) — v0.1.4까지는 실행 시점 main 최신이었다 · 실제 검증 = 다음 태그.

### 5-5. Linux 패키지 저장소 채널 — pkg.sosomlab.com(APT + RPM · 사용자 10-05)

> 상태(10-05): 앱 쪽 워크플로 `.github/workflows/linux-repo.yml` · 릴리스 노트의 설치 표/등록 명령(`release.yml`) · 형제 저장소 `../linux-repo/apps/nexa-sql.toml`(미커밋)까지 작성. **미검증 = 실제 dispatch · linux-repo publish · `apt`/`dnf` 실기**(TODO T-280).

**배포 채널 요약**(10-05 v0.1.5): brew(맥 · 열림) · **APT/RPM 저장소 pkg.sosomlab.com**(Linux · toml 등록 완료 · 신호 시크릿 `LINUX_REPO_DISPATCH_TOKEN` = **등록됨 10-08**(SosomLab/nexa-sql 저장소 시크릿 · fine-grained PAT = linux-repo Contents RW · 첫 자동 신호 publish 37738359314 · 그 전 기록: 사용자 몫 → 그때까지 publish 수동/정기) · **winget · choco(열림 · §5-3)** · 그 밖 = GitHub Release 설치본 직접 내려받기.

**사용자 설치 명령**(linux-repo README와 같다 · 한 번 등록하면 `apt upgrade`/`dnf upgrade`로 갱신):

```sh
# APT(Debian · Ubuntu)
sudo curl -fsSLo /usr/share/keyrings/sosomlab-archive-keyring.gpg https://pkg.sosomlab.com/sosomlab-archive-keyring.gpg
sudo curl -fsSLo /etc/apt/sources.list.d/sosomlab.sources https://pkg.sosomlab.com/apt/sosomlab.sources
sudo apt update && sudo apt install nexa-sql
# RPM(Fedora · RHEL 계열)
sudo curl -fsSLo /etc/yum.repos.d/sosomlab.repo https://pkg.sosomlab.com/rpm/sosomlab.repo
sudo dnf install nexa-sql
```

**구조**: 저장소(`SosomLab/linux-repo`)는 패키지 파일을 싣지 않는다 — 서명된 색인의 파일 경로를 이 저장소(nexa-sql)의 GitHub Release 자산으로 302 보낸다 · 최신 정식 릴리스 하나만 싣는다 · 등록 파일 = linux-repo `apps/nexa-sql.toml`(package `nexa-sql` · `[deb] amd64 = nexa-sql_{version}_amd64.deb` · `[rpm] x86_64 = nexa-sql-{version}-1.x86_64.rpm` — v0.1.4 릴리스 자산 이름과 대조함).

**규칙 셋**:

1. **rpm은 배포에 포함한다** — `.deb`와 함께 저장소 채널의 필수 자산이다. 릴리스마다 둘 다 있는지 확인한다(`linux-repo.yml`이 `.deb` 없음 = 실패 · `.rpm` 없음 = 경고로 알린다).
2. **자산 이름 규칙을 바꾸면 두 곳을 함께** — `linux-repo.yml`의 자산 확인 줄과 linux-repo `apps/nexa-sql.toml`.
3. **한 번 공개한 Release 자산은 지우거나 다시 올리지 않는다** — 서명된 색인의 해시가 그 파일을 가리킨다. 다시 올려야 하면 버전을 올린다.

**공개 뒤 확인(릴리스마다 · `homebrew.yml` ✓ 옆에)**: `linux-repo.yml` ✓ → linux-repo `publish` ✓ → <https://pkg.sosomlab.com/repo.json>의 nexa-sql 버전이 새 태그와 같은지.

**지금 없는 것**: arm64 자산(deb `arm64` · rpm `aarch64`) · RPM 생성 경로는 linux-repo에서도 아직 실행된 적 없음(linux-repo `docs/SETUP.md` 8단계 진행 중).



### 5-5-1. 확장 드라이버 릴리스(10-22 D-349 → 10-23 D-350 · `drivers.yml`)

- 드라이버 릴리스 = **같은 nexa-sql 저장소의 GitHub pre-release** · 태그 **`drivers-v<ver>`** 하나에 전 드라이버(D-350 · D-349의 드라이버별 `driver-<id>-v<ver>`을 대체) · 앱 태그 `v*`와 분리.
- 흐름(`.github/workflows/drivers.yml`) = 태그 푸시(또는 수동 실행) → 4 매트릭스(windows x86_64 · linux x86_64 · macos aarch64 · macos x86_64) cdylib 빌드 → `scripts/package-drivers.py`(자산 `nsql-driver-<id>-<ver>-<os>-<arch>.zip` = `nexa-driver.json` + cdylib + LICENSE.md) → `nexa-license-tool sign-file`(Actions 시크릿 **`NEXA_DRIVER_KEY_B64`**(봉투 base64) · **`NEXA_DRIVER_KEY_PASS`**(봉투 암호) · 없으면 실패) + `verify-file --pub drivers/keys/drv-v1.key.pub` → `scripts/bundle-drivers.py`(오프라인 번들 **`nsql-drivers-all-<ver>-<os>-<arch>.zip`** = 자산 + sig + sha256 + 색인 스냅샷 + README) → `gh release create --prerelease`(노트 = 영어 먼저 · 오프라인 안내) → `scripts/update-driver-index.py`로 `drivers/index.json` 갱신 커밋.
- **앱 설치본 = 드라이버 없는 판**(D-350) = `release.yml`의 `NSQL_FEATURES = --no-default-features --features nexa-sql/driver-oracle-oci,nsql-cli/driver-oracle-oci` · 포장 스크립트 3이 `NSQL_FEATURES`를 그대로 씀 · 남는 드라이버 = Oracle OCI(Instant Client 의존)뿐 · 나머지 = 첫 접속 때 자동 설치 또는 오프라인 번들.
- 절대 정식(Latest) 릴리스로 올리지 않는다 — Homebrew 탭·linux-repo 생성기가 `releases/latest`를 본다 · `homebrew.yml` · `linux-repo.yml` · `publish-windows-packages.yml`은 `v*` 태그 릴리스에만 반응(가드 `startsWith(github.event.release.tag_name, 'v')` · `drivers-v*`는 해당 없음).
- 한 번 공개한 자산은 지우거나 다시 올리지 않는다(색인 sha256이 가리킴) — 고치려면 버전을 올린다.
- 자산 크기(10-23) = `drivers-v0.1.0`(7종) Windows zip 0.20~2.29 MB · 오프라인 번들 6.75~7.69 MB · ★ `drivers-v0.1.1`(8종 · DuckDB 추가) = DuckDB zip Windows 19.6 MB · Linux 28.0 · macOS aarch64 40.5 · macOS x86_64 40.6 · 오프라인 번들 Windows 26.8 · Linux 35.7 · macOS 47.3/47.9 MB(자산 92).
- 앱 실행 파일 실측(Release · 10-23) = lite(설치본 기본) `nexa-sql.exe` 16.93 · `nsql.exe` 6.75 MB · full(`drivers-builtin`) 21.78 · 11.79 MB · 확장 cdylib 0.41(odbc)~4.48(mysql) MB(64 §4).
- ★ ODBC = 전 OS(10-23 · unixODBC · Linux/macOS 러너 = apt `unixodbc-dev` · brew `unixodbc`) → `drivers-v0.1.2`부터 odbc 자산이 4 OS 모두(그 전 릴리스는 Windows만).
- 🔧 CI 캐시(10-23 b2dd3a4) = 드라이버·앱 워크플로 4(ci · integration · drivers · release)는 rust-cache 복원 뒤 `target/*/build/libduckdb-sys-*`를 지운다(정확 일치 복원에서 `duckdb.lib` 누락 = LNK1181 · ≈60 MB 재다운로드).

### 5-6. 패키지 게시물 + 프로그램 내부 정보 = 영어(사용자 10-04 → 10-10 확장)

사용자 10-10: "패키지 게시에 대한 작업은 기본 문서와 설명, 버전 등 프로그램 내부의 정보들이 영어로 작성되도록 규칙에 반영". §5-3의 "제출물 영어" 규칙을 **프로그램·패키지 안에 박히는 정보와 동봉·링크되는 기본 문서**까지 넓힌다. 원칙 = **기본 언어(영어)는 하나 · 한국어는 i18n 층으로 덧붙이기만**.

**범위 셋**

| 급 | 무엇 | 자리(원장) | 상태 10-10 |
|---|---|---|---|
| ① 제출물 | winget 매니페스트 글 필드 · choco nuspec·스크립트 · PR/검수 코멘트 | §5-3 그대로 | ✅ |
| ② 프로그램·패키지 안의 정보 | Cargo `description`(바이너리 크레이트) · exe VERSIONINFO(`*.rc`) · MSI(`Package`·`SummaryInformation`·ARP) · `Info.plist` · deb `control` · rpm `.spec` · `.desktop` 기본 키 · cask `desc` · `--version`/`--help`·About 창의 **기본** 출력(`Msg` 영어 열) · pkg 환영문 · `postinstall`/`uninstall.sh` 출력 · THIRD-PARTY-NOTICES 머리글 · 동봉 고지(`assets/dbms/NOTICE.md`) · **버전 표기** = SemVer 숫자 + 영어 접미(`-dev.<sha>` · `-rc`) | ✅ 전부 영어(10-10 바꾼 자리 = §5-2 표) · NOTICE.md 본문만 한국어 → T-320 ③ |
| ③ 기본 문서 | 패키지가 동봉하는 문서(`packaging/lib.sh` 공통 = LICENSE 2종 · README · THIRD-PARTY-NOTICES) + 메타데이터 URL이 가리키는 문서(Homepage/ProjectUrl = GitHub README · ReleaseNotesUrl = 릴리스 노트) | LICENSE.md 영어 + `LICENSE.ko.md` ✅ · 릴리스 노트 영어 절 먼저 ✅ · **README 한국어** → T-320 ① |

**규칙**

1. **기본 = 영어 하나.** 위 자리의 원문(소스·템플릿·리터럴)은 영어로 쓴다. 한국어는 **덧붙이는 층**으로만 — GUI/CLI 문구 = `nsql-i18n::Msg` 한국어 열 · `.desktop` `Comment[ko]`/`GenericName[ko]` · `LICENSE.ko.md` · `README.ko.md`. 영어를 지우고 한국어로 바꾸는 변경은 없다.
2. **버전·식별 정보에 한글 없음.** 버전은 SemVer 숫자(+ 영어 접미) · 제품명 `Nexa SQL`/`nsql` · 제조사 `SosomLab` · 저작권 줄 `Copyright (c) 2026 SosomLab - PolyForm Noncommercial 1.0.0`를 모든 OS 메타가 같은 글로.
3. **한국어로 남겨도 되는 것** = 저장소 내부 문서(docs/ · journal) · 빌드 스크립트·워크플로의 **주석**과 CI 로그 문구(`note`/`die` · `::error::`) · 코드 주석 · 사용자와의 대화·보고(CLAUDE.md "모든 답은 한글로" 그대로). 패키지 안에 **파일로 들어가는** 스크립트(choco `tools/*.ps1` · pkg `postinstall`/`uninstall.sh`)는 주석까지 영어가 바람직하되, 지금은 **사용자에게 보이는 출력**을 필수로 한다(주석은 T-320 ②).
4. **점검 = `scripts/pkg-text-english-check.sh`** — 위 자리에서 한글 줄을 찾으면 실패(주석 · `[ko]` 키 제외 · `--notices <생성 파일>`로 THIRD-PARTY-NOTICES 전체까지). 릴리스 절차(§3 · 태그 전)에서 1회 · 새 패키지 자리(새 OS · 새 채널 · 새 exe)가 생기면 이 스크립트에 `check` 줄 하나 + §5-2 표 한 줄.
5. **보고는 종전 규칙대로** — 사용자에게는 영어 원문 + 한글 요약.

**10-10 적용분**(117차 mac): Cargo `description` 2(`crates/nexa-sql` · `crates/nsql-cli` — 종전 "지금은 dry-run 플래너"는 낡은 글이기도 했다) · deb `control` 설명 본문 · rpm `%description` · pkg `welcome.txt` · `uninstall.sh`/`postinstall` echo · `scripts/third-party-notices.py` 머리글·절 제목·`(unspecified)` · 점검 스크립트 신설 → 실행 결과 전부 ✓.

**남은 적용 = T-320** ① README 영어 주판(`README.md` 영어 · 지금 글은 `README.ko.md`로 — 패키지 동봉 + GitHub 첫 화면 · 위키 링크는 그대로) ② 패키지 안 스크립트 주석 영어 ③ `crates/nexa-sql/assets/dbms/NOTICE.md` 영어(상표·출처 고지 = THIRD-PARTY-NOTICES에 그대로 실림 · 법적 문구라 번역 뒤 사용자 확인) ④ 점검 스크립트를 `release.yml` 포장 전 단계에 배선 ⑤ **위키(docs/wiki · 사용자 설명서) 영어판** = 분량이 커 사용자 결정(영어 주판 + 한국어 병행 / 한국어 유지 중 택일 · 결정 대기).
