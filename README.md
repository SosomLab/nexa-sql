# Nexa SQL

English | [한국어](README.ko.md)

**A lightweight SQL client (IDE) that looks the same on Windows, macOS and Linux, with the `nsql` CLI.**
All Rust · a single executable · its own CPU rasterizer ([nexa-ui](../nexa-ui)) · no Qt, WebView or Electron.

- ★ **SQL*Plus-style session variables on every DBMS** — `EXEC :V := 'x'` · `SELECT … INTO :V` · `PRINT` · REFCURSOR · `connect user/pass@host:1521/db;` inside the editor. On SQL Server, several statements see the same variable too (rewritten to `sp_executesql` with OUTPUT).
- Databases: Oracle · SQL Server · PostgreSQL · MySQL/MariaDB · SQLite, plus DuckDB · ClickHouse · Db2 and other databases through ODBC — one app, with a dialect layer.
- The editor follows Sublime Text conventions, and extensions use the Sublime package layout (`.sublime-syntax` and the other file formats as they are).

## Install

| OS | Install |
| --- | --- |
| Windows x64 | `winget install SosomLab.NexaSQL` · `choco install nexa-sql` · or the `.msi` from [Releases](https://github.com/SosomLab/nexa-sql/releases/latest) |
| macOS (Universal) | `brew install --cask kiros33/tap/nexa-sql` · or the `.pkg` / `.dmg` |
| Linux x86_64 | The signed repository at <https://pkg.sosomlab.com/> (`apt install nexa-sql` / `dnf install nexa-sql`) · or the `.deb` / `.rpm` |

Installers only (no portable build). The installer bundles only the Oracle OCI driver, which needs Oracle Instant Client. Every other driver, including Oracle Thin (pure Rust, no Instant Client), is a signed extension package that is downloaded and installed the first time you connect (setting `driver.auto_install`, on by default). Builds are not code-signed yet: macOS Gatekeeper and Windows SmartScreen will warn.

## What you can do

- **Connect** — a connection string in the login window (`oracle://…` · `mssql://…` · `postgres://…` · `mysql://…` · a SQLite file) or a saved profile. Profiles are shared by the GUI and the CLI; passwords are stored encrypted.
- **Write and run SQL** — run a statement or a whole script, code completion and outline, Goto Anything (Ctrl+P), SQL formatting, bookmarks, local history and Git status for files.
- **Browse objects** — Object Explorer per DBMS with filters, object detail panel, generated DDL and SQL, object find.
- **Work with results** — a fast result grid; edit, add and delete rows with safety checks (every generated UPDATE or DELETE must touch exactly one row, otherwise the change is rolled back).
- **Edit table structure** — columns, keys/constraints and indexes in a grid, with a live DDL preview, risk checks and an object backup before Apply.
- **See what was sent** — a transaction log (statement · bind values · statement with values) and an Output tab for server messages (DBMS_OUTPUT · PRINT · RAISE NOTICE).
- **Move data** — bulk load files into a table (the Import Data window: CSV · TSV · JSON Lines; `nsql import` also reads JSON · XLSX · Parquet), export to CSV · TSV · JSON · JSON Lines · INSERT statements · XLSX · Parquet.

## The `nsql` CLI

The installer also puts `nsql` on your path. It uses the same core as the GUI.

```sh
nsql run -c "postgres://user@host:5432/db" script.sql      # run a script
nsql shell -c sqlite:app.db                                 # interactive shell
nsql export -c sqlite:app.db -t emp -f json -o emp.json     # export a table
nsql import -c sqlite:app.db -t emp emp.csv                 # bulk load a file
nsql plan --dialect mssql examples/golden-session-vars.sql  # how a script will run, without a database
nsql cat -c prod tables                                     # catalog: objects · columns · DDL
nsql --help                                                 # all commands
```

## Documentation

User guide: the [wiki](https://github.com/SosomLab/nexa-sql/wiki) (source in [`docs/wiki/`](docs/wiki/Home.md)). Design notes, research and the work log are in [`docs/`](docs/) (written in Korean) — start with the [docs/00 foundation report](docs/00-foundation-report.md).

Build from source: `cargo run -p nexa-sql` (GUI) · `cargo run -p nsql-cli -- --help` (CLI). Developer builds include all drivers.

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md) — free for personal and noncommercial use; commercial use needs a separate license. ([Korean](LICENSE.ko.md))
