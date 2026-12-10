# Transaction log

**English** | [한국어](Transaction-Log-ko)

Open it with **View ▸ Transaction Log** (or the Transaction log button on the toolbar). Each statement you run is added as a line, and each line carries the duration · row count · result · **transaction outcome** (committed · rolled back · pending · auto). Rolled-back statements are shown dimmed with a strikethrough.

![Transaction log window](images/transaction-log.png)

*Transaction log window — statement · time taken · row count · result · transaction*

## Down to the bind variables — three layers

For statements from grid editing or with `:name` binds, the "Statement" column of the table alone does not tell you which row they touched. **Click a row** to open the details below the table.

| Layer | What |
|---|---|
| ① Statement as sent (bind form) | Exactly what was sent to the server (bind form · `WHERE "ID" = :P2`) |
| ② Bind variables | A table of name · type · value (OUT variables are marked `(OUT)`) |
| ③ Statement with values substituted | The statement with the values from ② put into the `:name` places of ① (`WHERE "ID" = 'A001'`) |

③ is **a statement built by the app for reading**. The server received the bind form in ①. `:name` inside strings · comments · quoted identifiers and PostgreSQL `::` casts are not replaced, and OUT variables and names not in the list stay as `:name`.

- Clicking the same row again or clicking an empty area closes the details.
- Wheel over the details = scrolls only the details.
- Right-click a row: **Copy statement** · **Open in new editor tab** · **Copy statement with values** · **Open statement with values in new tab**.

For a statement without binds, ② shows "(no bind variables)" and ③ is the same as ①.

## Filtering

- Search box = partial match on the statement.
- **All queries** (off = user statements only · on = including explorer and helper queries) · **Previous transactions** (closed transactions too) · **This tab only**.
- With two or more sessions, a "Session" column appears at the right end.

## Statements that count as changes (2026-12-10)

In manual-commit mode, a transaction that only **read** data is closed for you after the results arrive. Statements that start like a query but **write** count as changes and stay pending until you commit or roll back: `SELECT … INTO <new table>` (SQL Server · PostgreSQL), `WITH … INSERT/UPDATE/DELETE/MERGE`, and a CTE that changes data (PostgreSQL `WITH d AS (DELETE … RETURNING *) SELECT …`). A read-only profile refuses them, and a production profile holds them for confirmation. `SELECT … INTO :v` (a session variable) and `SELECT … FOR UPDATE` stay reads. Writes that also return rows — `DELETE … RETURNING`, SQL Server `UPDATE … OUTPUT`, PostgreSQL `EXPLAIN ANALYZE <INSERT/UPDATE/DELETE>` (which really runs the statement) — are counted as pending changes too. Earlier versions treated these statements as reads, so in manual-commit mode a table made by `SELECT … INTO` could disappear without a message. Earlier versions also sent a PostgreSQL data-changing CTE (`WITH d AS (DELETE … RETURNING *) SELECT …`) through a server cursor, which PostgreSQL refuses (`0A000`), so the statement failed with an error and changed nothing; it now runs as a plain statement and counts as a pending change.
