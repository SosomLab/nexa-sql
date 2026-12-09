# Nexa SQL

English | [한국어](README.ko.md)

**A lightweight SQL client (IDE) that looks the same on Windows, macOS and Linux, with the `nsql` CLI.**
All Rust · a single executable · its own CPU rasterizer ([nexa-ui](../nexa-ui)) · no Qt, WebView or Electron.

- ★ **SQL*Plus-style session variables on every DBMS** — `EXEC :V := 'x'` · `SELECT … INTO :V` · `PRINT` · REFCURSOR · `connect user/pass@host:1521/db;` inside the editor. On SQL Server, several statements see the same variable too (rewritten to `sp_executesql` with OUTPUT).
- Oracle and SQL Server are tier 1, PostgreSQL · MySQL · SQLite tier 2, Tibero · Altibase · CUBRID (ODBC) tier 3 — one app, with a dialect layer.
- The editor follows Sublime Text conventions, and extensions use the Sublime package layout (`.sublime-syntax` and the other file formats as they are).

## Install

| OS | Install |
| --- | --- |
| Windows x64 | `winget install SosomLab.NexaSQL` · `choco install nexa-sql` · or the `.msi` from [Releases](https://github.com/SosomLab/nexa-sql/releases/latest) |
| macOS (Universal) | `brew install --cask kiros33/tap/nexa-sql` · or the `.pkg` / `.dmg` |
| Linux x86_64 | The signed repository at <https://pkg.sosomlab.com/> (`apt install nexa-sql` / `dnf install nexa-sql`) · or the `.deb` / `.rpm` |

Installers only (no portable build). Drivers are downloaded as signed packages and installed on the first connection (only the Oracle OCI driver is bundled, and it needs an Instant Client). Builds are not code-signed yet: macOS Gatekeeper and Windows SmartScreen will warn.

## What works now (M1 and M2 in progress)

```sh
# Plan only (no database needed)
cargo run -p nsql-cli -- plan --dialect mssql examples/golden-session-vars.sql
# Session variables round trip on SQLite
cargo run -p nsql-cli -- run -c sqlite::memory: examples/sqlite-session-vars.sql
# Oracle / SQL Server (integration tests pass on real servers — docs/20)
cargo run -p nsql-cli -- run -c "oracle://user:pass@host:1521/svc" script.sql
cargo run -p nsql-cli -- run -c "mssql://user:pass@host:1433/db" script.sql
cargo run -p nsql-cli -- export -c sqlite:app.db -t emp -f json -o emp.json
cargo run -p nsql-cli -- shell -c sqlite::memory:
# Minimal GUI window (connect · edit · ⌘/Ctrl+Enter to run · grid)
cargo run -p nexa-sql -- sqlite::memory:
```
Real-server checks run in GitHub Codespaces (one Docker container per DBMS) or in the `integration` workflow — [docs/20](docs/20-testing-codespaces.md). Oracle needs an Instant Client at run time (to be replaced when an official pure-Rust driver reaches GA). The editor is still a placeholder (`TextBox`) — the plan for the real editor is in [docs/17](docs/17-editor-incremental-plan.md).

Design notes, research and the work log are in [`docs/`](docs/) (written in Korean) — start with the [docs/00 foundation report](docs/00-foundation-report.md).

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md) — free for personal and noncommercial use; commercial use needs a separate license. ([Korean](LICENSE.ko.md))
