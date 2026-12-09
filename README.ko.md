# Nexa SQL

[English](README.md) | 한국어

**3-OS(Windows · macOS · Linux)에서 똑같이 생긴, 가벼운 SQL 클라이언트(IDE) + CLI `nsql`.**
전부 Rust · 단일 실행 파일 · 자체 CPU 래스터라이저([nexa-ui](../nexa-ui)) · Qt·WebView·Electron 없음.

- ★ **SQL*Plus식 세션 변수를 모든 DBMS에서** — `EXEC :V := 'x'` · `SELECT … INTO :V` · `PRINT` · REFCURSOR · 편집기 안 `connect user/pass@host:1521/db;`. SQL Server에서도 다수 문장이 같은 변수를 본다(`sp_executesql` OUTPUT 재작성).
- 데이터베이스: Oracle · SQL Server · PostgreSQL · MySQL/MariaDB · SQLite, 그리고 DuckDB · ClickHouse · Db2 · ODBC로 붙는 그 밖의 DB — 단일 앱, 방언 계층.
- 편집기는 Sublime Text 관습, 확장은 Sublime 패키지 구조(`.sublime-syntax` 등 그대로).

## 설치

| 운영체제 | 설치 |
| --- | --- |
| Windows x64 | `winget install SosomLab.NexaSQL` · `choco install nexa-sql` · 또는 [Releases](https://github.com/SosomLab/nexa-sql/releases/latest)의 `.msi` |
| macOS (Universal) | `brew install --cask kiros33/tap/nexa-sql` · 또는 `.pkg` / `.dmg` |
| Linux x86_64 | 서명된 저장소 <https://pkg.sosomlab.com/>(`apt install nexa-sql` / `dnf install nexa-sql`) · 또는 `.deb` / `.rpm` |

설치본만 배포한다(포터블 없음). 설치본에는 Oracle OCI 드라이버만 들어 있고 Oracle Instant Client가 필요하다. 그 밖의 드라이버는 Oracle Thin(순수 Rust · Instant Client 불필요)을 포함해 모두 서명된 확장 패키지로, 처음 접속할 때 내려받아 설치된다(설정 `driver.auto_install` · 기본 켬). 아직 코드 서명이 없어 macOS Gatekeeper · Windows SmartScreen이 경고한다.

## 할 수 있는 것

- **접속** — 로그인 창의 접속 문자열(`oracle://…` · `mssql://…` · `postgres://…` · `mysql://…` · SQLite 파일) 또는 저장한 프로필. 프로필은 GUI와 CLI가 함께 쓰고 비밀번호는 암호화해 둔다.
- **SQL 작성 · 실행** — 문장 하나 또는 스크립트 전체 실행 · 코드 완성과 개요 · Goto Anything(Ctrl+P) · SQL 포맷 · 북마크 · 로컬 기록 · 파일의 Git 변경 표시.
- **객체 탐색** — DBMS별 객체 탐색기와 필터 · 객체 상세 패널 · DDL · SQL 생성 · 객체 찾기.
- **결과 다루기** — 빠른 결과 그리드 · 행 편집 · 추가 · 삭제와 안전 검사(자동으로 만든 UPDATE · DELETE는 정확히 1행에만 닿아야 하고, 아니면 되돌린다).
- **테이블 구조 편집** — 컬럼 · 키/제약 · 인덱스를 그리드로 고치고, DDL 미리보기 · 위험 검사 · 적용 전 객체 백업.
- **보낸 것 확인** — 트랜잭션 로그(문장 · 바인드 값 · 값을 넣은 문장)와 서버 메시지(DBMS_OUTPUT · PRINT · RAISE NOTICE)를 모으는 Output 탭.
- **데이터 옮기기** — 파일을 표에 대량 적재(Import Data 창: CSV · TSV · JSON Lines · `nsql import`는 JSON · XLSX · Parquet도) · CSV · TSV · JSON · JSON Lines · INSERT 문 · XLSX · Parquet로 내보내기.

## CLI `nsql`

설치본이 `nsql`도 경로에 둔다. GUI와 같은 코어를 쓴다.

```sh
nsql run -c "postgres://user@host:5432/db" script.sql      # 스크립트 실행
nsql shell -c sqlite:app.db                                 # 대화형 셸
nsql export -c sqlite:app.db -t emp -f json -o emp.json     # 테이블 내보내기
nsql import -c sqlite:app.db -t emp emp.csv                 # 파일 대량 적재
nsql plan --dialect mssql examples/golden-session-vars.sql  # DB 없이 스크립트가 어떻게 돌지
nsql cat -c prod tables                                     # 카탈로그: 객체 · 컬럼 · DDL
nsql --help                                                 # 명령 전체
```

## 문서

사용 안내 = [위키](https://github.com/SosomLab/nexa-sql/wiki)(원본 [`docs/wiki/`](docs/wiki/Home-ko.md)). 설계 · 조사 · 진행 기록은 [`docs/`](docs/) — 시작은 [docs/00 기반 보고서](docs/00-foundation-report.md).

소스에서 빌드: `cargo run -p nexa-sql`(GUI) · `cargo run -p nsql-cli -- --help`(CLI). 개발 빌드는 드라이버를 모두 내장한다.

## 라이선스

[PolyForm Noncommercial 1.0.0](LICENSE.md) — 개인·비상업 무료, 상업적 사용은 별도 라이선스. ([한국어](LICENSE.ko.md))
