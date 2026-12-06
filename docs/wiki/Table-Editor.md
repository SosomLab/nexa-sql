# Table editor — change a table's structure in a grid

**English** | [한국어](Table-Editor-ko)

The table editor opens a table as a tab where you edit its **columns, keys/constraints and indexes** in a grid. While you edit, the generated DDL is shown live at the bottom. Nothing is sent to the server until you press **Apply…** and confirm the script in the preview window.

Works with Oracle · PostgreSQL · SQL Server · MySQL/MariaDB · SQLite. For other databases the status bar says "The table editor does not support this database".

![Table editor](images/table-editor.png)

*Table editor — the new column is marked `+`, the changed one `*`; the DDL preview follows every edit*

## Opening it

| Way | How |
|---|---|
| An existing table | Explorer: right-click a table ▸ **Edit Structure…** |
| From the details panel | Explorer: select a table (or one of its columns · indexes · constraints) ▸ click the small table icon at the right of the Object details bar |
| A new table | Explorer: right-click the **Tables** folder ▸ **New Table…** |
| A view (Oracle · PostgreSQL · MySQL · MariaDB · SQL Server) | Explorer: right-click a view ▸ **Edit Structure…** — rename it and change comments; the definition SQL opens in a source tab with **Open Definition** (a new view is written in a source tab, not here) |
| A sequence (Oracle · PostgreSQL · SQL Server) | Explorer: right-click a sequence ▸ **Edit Structure…** · a new one: right-click the **Sequences** folder ▸ **New Sequence…** |
| Command Palette | "Edit Structure" (`obj.edit_structure` · no default key — bind one in the keymap if you use it often) |
| From SQL text | Hold Ctrl and rest the pointer on a table name in the editor ▸ **Edit Structure…** on the card (see [Object links](Object-Links)) |

Each table opens in its own tab titled **Table: name** (a new one = **New table**; a view = **View: name**; a sequence = **Sequence: name**). The tab shows a dot while it has changes that are not applied yet.

### Without a license

The table editor is a licensed feature. Without a license it still works (free for non-commercial use): the first time you open it after starting Nexa SQL, the tab shows a notice — "Table editor - licensed feature" — with **OK** and **License…**. **OK** becomes available after 3 seconds; until you press it the editor does not accept edits. The notice is shown once per run. **License…** opens the License window, where you can request a license for commercial use.

## The screen

- **Top** — table name and table comment.
- **Section buttons** — **Columns** · **Keys** · **Indexes** · **History**, then **Add** · **Remove** · **Up** · **Down**. The Columns section also has **New index** (see *Adding an index*).
- **Right side** — "N statement(s) to apply" (or "No changes") and **Refresh** · **Revert** · **Apply…**. While the server is working, the count is replaced by a progress text (see *While the server is working*).
- **Grid** — one row per column / constraint / index. The marker in front of a row is `+` for a new row and `*` for a changed one.
- **Warning line** — changes that cannot be applied (see *Limits*).
- **DDL preview** — the statements that Apply would run, updated on every edit. Read-only; right-click to copy.

| Section | Cells |
|---|---|
| Columns | Name · Type · Not null (check) · Default · Comment |
| Keys | Name · Kind (Primary / Unique / Foreign / Check) · Columns · References / expression |
| Indexes | Name · Unique (check) · Columns |

## Editing

- Click a selected cell again, double-click it, press **Enter**, or just start typing to edit. **Tab** moves to the next cell, **Esc** cancels.
- **Type list** — while you edit a **Type** cell in the Columns section, a list of that database's common types opens under the cell (above it when there is no room below). It narrows to the types that start with what you typed. **↑ / ↓** then **Enter**, or a click, puts the type in and finishes the edit; **Esc** closes only the list. You can still type any other type by hand.
- Click a check cell to flip it. For a **new** constraint, clicking Kind cycles Primary → Unique → Foreign → Check.
- **Add** puts a new row at the end. Set `tbledit.add_row` to **After the selected row** to put it under the selected row instead — only MySQL can really place a column in the middle; on the other databases the column is still added at the end of the table. **Delete** (or **Remove**) removes the selected row.
- **Revert** drops all edits and goes back to what was read from the server. **Refresh** reads the structure again.
- **Undo / redo** — **Ctrl+Z** takes back one change at a time: a confirmed cell, an added or removed row, a flipped check, a moved row, or a **Revert**. **Ctrl+Y** (or **Ctrl+Shift+Z**) puts it back (macOS: **Cmd+Z** / **Cmd+Shift+Z**). These are the usual `edit.undo` / `edit.redo` keys; up to 200 steps are kept. While a cell is open for editing, the same keys undo the typing inside the cell. Reading the structure from the server again (Refresh, or after an Apply) clears the steps.
- **Closing a tab with unapplied changes** — the first close keeps the tab and the status bar says "Unapplied table changes - close the tab again to discard them". Close it again within a few seconds (`editor.close_confirm_ms`, 3 seconds by default) to discard the edits. Nothing was sent to the server.
- New names follow the database's own folding — unquoted names become upper case on Oracle and lower case on PostgreSQL. Wrap a name in `"…"` to keep it exactly as typed. Turn `tbledit.fold_names` off to keep every new name as typed (it is quoted in the script when the database needs that).
- Type several columns as a comma-separated list in the Columns cell of a key or an index. While you type, a list of the table's columns opens under the cell: it narrows to the columns that start with what you typed after the last comma, and leaves out the columns that are already in the cell. **↑ / ↓** then **Enter**, or a click, puts the name in and keeps the cell open — type a comma and pick the next one.
- In an index, write `DESC` after a column name for a descending column — `A, B DESC`. Ascending is the default and is not shown (`ASC` is accepted and dropped). The sort order you see on an index read from the server is the one on the server.
- **Index comment** (PostgreSQL, SQL Server, MySQL, MariaDB) — the fourth column of the Indexes section. A comment you change is applied with `COMMENT ON INDEX` (PostgreSQL) or the `MS_Description` extended property (SQL Server). MySQL and MariaDB cannot change only the comment, so the index is dropped and added again in one `ALTER TABLE` statement (marked as a warning). When an index is created again because its columns or Unique changed, its comment is kept. Oracle and SQLite have no index comments, so the cell is locked.
- **Index options** (PostgreSQL, SQL Server) — the Options column of the Indexes section holds the index options as one line: PostgreSQL `USING <method>`, `INCLUDE (…)`, `WHERE <condition>`; SQL Server `CLUSTERED`, `INCLUDE (…)`, `WHERE <condition>`. Words can be in any case and order (everything after `WHERE` is the condition); the editor rewrites the line in its normal form, for example `include(a) using hash` becomes `USING hash INCLUDE (a)`, and refuses a clause the database does not accept. Options read from the server are shown here instead of locking the index, and they are kept when the index is created again. Changing the options creates the index again. A column renamed in the Columns section is not renamed inside the condition or the included columns. On SQL Server, the preview header also notes included columns, filter conditions, incoming foreign keys, user statistics and computed columns that depend on a column you are altering. Other databases keep their index options locked.
- **Foreign key definition** — the References cell is `table(column, …)` followed by the optional rules, for example `parent(id) ON DELETE SET NULL ON UPDATE CASCADE`. Leave a rule out for the database default (`NO ACTION`). A table in another schema is written `schema.table`. Oracle has no `ON UPDATE`. For a check, the cell is the expression.
- **Storage options** (Options section) — one row per table option, edit the Value cell: Oracle tablespace (moved with `MOVE TABLESPACE … UPDATE INDEXES`) · compression · logging; PostgreSQL tablespace · fillfactor (empty = `RESET`) · `UNLOGGED`; MySQL / MariaDB engine · row format · default character set and collation (existing columns keep theirs) · next `AUTO_INCREMENT` value; SQL Server data compression. An option that rewrites the table is marked as a warning and the preview shows the row count. Options that can only be set when the table is created (for example SQLite `WITHOUT ROWID` · `STRICT`) are locked on an existing table.
- **Sequence properties** (Properties section) — increment · minimum · maximum · cache · cycle · order (Oracle) · type (PostgreSQL; SQL Server only for a new sequence) · last value (read only) · restart (fill in a value to set the next value; leave empty to keep it). Only the properties you change are sent, in one `ALTER SEQUENCE`. Restarting or lowering the maximum is marked as a warning. A sequence comment can be changed on PostgreSQL only.

### Adding an index

- **From a column** — in the **Columns** section, select a column and press **New index**. The editor switches to the **Indexes** section with a new index row that already has that column. The button is off when the selected column has no name yet, and when the tab is read-only.
- **From the Indexes section** — press **Add**, then fill in the Columns cell.
- **Name** — a new index is named from a template, `{table}_{columns}_{unique?u:}index` by default: an index on column `name` of table `item` is `item_name_index`, and it becomes `item_name_uindex` when you check **Unique**. The name follows the columns and the Unique check until you type a name of your own. If another index in the list already has that name, a number is added (`item_qty_index2`). The name is folded like any other new name (upper case on Oracle). Indexes that were read from the server keep their names. Change the template with `tbledit.index_name` (see *Setting*).
- **Apply** creates it with `CREATE INDEX` or `CREATE UNIQUE INDEX`.

## Applying

1. Press **Apply…**. The preview window opens **right away** with the script. In the background Nexa SQL reads the table from the server once more and runs the risk checks (row counts for changes such as adding NOT NULL). Until that finishes the window is read-only, its **Apply** button is off, and the note line says "Checking the table on the server - [Apply] turns on when the check finishes". With `tbledit.risk_check` off the counts are skipped — except on production connections, where they always run.
2. If the table was changed on the server after you opened it, or it could not be read, the note line says so, **Apply stays off and nothing is applied** — close the window, press Refresh and edit again.
3. When the check finishes, **Apply** turns on and the header of the script is complete: the number of statements, a `PRODUCTION` line for production connections, `DANGER` / `WARNING` lines, a `NOTE` line when a changed constraint is dropped and added again, and any check result that is not zero. On SQL Server there is also a `NOTE` line for each column whose type or NULL setting you changed while an index or a key uses it — the server can refuse `ALTER COLUMN` in that case; the statement is still in the script, and if the server refuses it, drop that index or constraint first and add it back afterwards. You can now edit the script in this window (see *Editing the script in the preview* below).
4. Press **Apply** in that window. The statements run **one at a time** on that server's session. The table is backed up first (see [Explorers and filters](Explorers-and-Filters) — object backup).
5. If a statement fails, the run **stops there**: "Stopped after n of m statement(s)". The statements before it stay applied (DDL is not rolled back automatically), and the edits that were not applied stay in the tab so you can fix them and apply again. Set `tbledit.on_failure` to **Discard** to reload the structure from the server and drop those edits instead.
   - A changed constraint is applied as `DROP` then `ADD`. If the `ADD` fails on existing data, the run stops with the constraint **removed**: fix the data or the definition and apply again — only the `ADD` is left to run. The object backup has the original definition.
6. After a successful run the structure is read again and the tab is clean.

### While the server is working

While the statements are running, and while the tab is waiting for the server (opening a table, **Refresh**, the check after **Apply…**, the re-read after a run), **that tab is locked**: cells and buttons do not respond, the grid is dimmed, and the place of the change count shows what is going on — "Applying 2 of 5…", "Reading from the server…" or "Checking the table on the server…". Edits made in that gap would be lost or mixed up when the answer arrives, so they are not accepted.

- You can still switch sections, scroll, and select or copy text in the DDL preview.
- While the tab is only waiting for a read, **Refresh** stays available so you can ask again.
- Only that tab is locked — the rest of the window keeps working.

On a production connection the usual production guards apply (confirmation and backup). Set `tbledit.prod` to **Deny (read-only)** to open tables on production connections for viewing only — such a tab shows **Read-only** in the status bar.

### Editing the script in the preview

The preview window is editable. If you change the script, **Apply** runs **what the window shows**, not the generated statements:

- The text is split into statements — on SQL Server into batches at `GO` lines — and they run one at a time, with the same backup and the same stop-at-the-first-error rule. Parts that are only comments are skipped.
- Nexa SQL does not check an edited script again. It runs what you wrote, as if you had run it in an editor.
- Afterwards the structure is read again from the server. When every statement succeeded, the tab shows the table **as it now is** and the edits you had made in the grid are **dropped** — once you edit the script, the script is what counts, not the grid. A change you left out of the script has to be entered again.
- If the script stops at an error, it is handled like any stopped Apply: the grid edits stay (or are dropped when `tbledit.on_failure` is **Discard**).
- Whatever the script added on the server (a column, a key, an index) appears in the grid as part of the table.

## History

Every Apply is recorded, whether it finished or stopped. The **History** section lists the runs made in this tab, newest first:

| Column | Content |
|---|---|
| When | time of the run |
| Result | "Applied n of m statement(s)" or "Stopped after n of m" |
| Script file | the saved script |

Double-click a row (or press **Enter**) to open that script in an editor tab.

The statements that were sent are saved next to the table's object backups, in the `backups/objects` folder of the settings folder, as `<profile>_<schema>.<table>_TABLE.<timestamp>_applied.sql`. The header comment says how many statements were applied. For a stopped run it also has a `STOPPED` line, and the last statement in the file is the one that failed. A script that you edited in the preview has a `Source: script edited in the preview window` line.

Closing the tab clears the list. The files stay.

## If the editor hits an internal error

If the table editor itself fails (a bug in Nexa SQL), only that tab is closed. Other tabs and sessions keep working, and the error does not send anything to the server. A notice tells you so, and its **Open report** button opens the report file in an editor tab.

The report is saved in the settings folder as `crash/objedit-<time>.txt`. It has the time, the program version, the tab, the error text and the edits that were in the tab at that moment, so you can enter them again. It is a local file and is not sent anywhere — attach it when you report the problem.

## Limits

- **No table re-creation** (except SQLite, see below). A change that would need the table to be dropped and re-created is never applied — it is listed on the warning line instead.
  - Moving a column to another position: only MySQL/MariaDB can do it with a statement.
  - SQLite: changing a column's type, NOT NULL, default or constraints is blocked (adding and renaming columns works) unless you turn on `tbledit.sqlite_rebuild`. Then the editor re-creates the table in a single transaction: it builds a new table, copies the rows, drops the original and renames the new one, and puts back the indexes, triggers and the views that use the table. It commits only when the row count is the same, no foreign key is violated and every view still opens; otherwise everything is rolled back and the original table is unchanged. The preview shows the statements and a note line. A table that uses something the editor cannot reproduce (CHECK, COLLATE, AUTOINCREMENT, generated columns …) is refused and stays blocked, with the reason. Re-creation is also refused together with a table rename (apply the rename separately) and when you edited the script in the preview. No copy of the database file is made. SQLite has no comments. With the same setting on, a SQLite view can also be renamed: the view is dropped and created again under the new name with the same definition, in one transaction that commits only when the new view opens. A view that other views or triggers use, a TEMP view, and a view whose definition starts with a comment are refused.
- **Identity and generated columns** — on Oracle · PostgreSQL · SQL Server · MySQL/MariaDB the editor reads whether a column is an identity (auto-increment) column or a generated (computed · virtual) column, and **locks** (dims) the cells it could not change without losing that.
  - Identity column: Not null and Default are locked. The type can still be changed — the column stays an identity column.
  - Generated column: Type, Not null and Default are locked.
  - For both, renaming, the comment and removing the column still work where the database allows.
  - MySQL/MariaDB: a column with attributes that a change would rewrite as a whole (auto-increment · `unsigned` · `ON UPDATE` · `ENUM`/`SET` values · generated) is locked except for its name.
  - Selecting such a column shows a one-line note under the grid — for example "the editor cannot keep: identity / auto-increment". To change a locked setting, do it yourself in an editor.
  - A PostgreSQL `serial` column is an ordinary column with a `nextval(…)` default and is not locked.
  - SQLite: these attributes are not read, and a generated column of a SQLite table (seen with a `VIRTUAL` one) is not listed in the Columns section at all — a known limit. When the attributes could not be read on another database, no column is locked.
- **Foreign keys and checks read from the server** — on Oracle · PostgreSQL · SQL Server · MySQL you can edit their columns and definition; the change is applied as `DROP` then `ADD` (see *Applying*). A constraint with an attribute the editor cannot write back is **locked** — its Columns and definition cells are dimmed, and it can only be renamed or removed: deferrable · disabled or not validated (`DISABLE` · `NOVALIDATE` · `NOT VALID` · `NOCHECK` · `NOT ENFORCED`) · PostgreSQL `MATCH FULL` · SQL Server `NOT FOR REPLICATION`. When you select a locked constraint, a one-line note under the grid says that it can only be renamed or removed, and names the attribute the editor cannot keep — for example "the editor cannot keep: disabled · not validated". To change a locked constraint, remove it and create it again yourself in an editor. On other databases, or when the attributes could not be read, every foreign key and check read from the server is rename / remove only. New foreign keys and checks are free.
- An index that only backs a primary key or a unique constraint is listed under Keys, not under Indexes.
- **Indexes are name · unique · columns with their sort order (ASC / DESC).** Collation, index comments and database-specific options (index method · clustered · `INCLUDE` · `WHERE`) cannot be set here. Changing the columns or the Unique check of an existing index is applied as `DROP INDEX` then `CREATE INDEX`; a descending column stays descending.
- **Locked indexes** — an index that the editor could not create again as it is can only be renamed or removed, and its Columns cell is dimmed. That is an index with: an expression (function-based) column (shown as the expression on Oracle, as `(expression)` on PostgreSQL and SQLite) · included columns (`INCLUDE`) · a filter (partial index) · an index type other than the ordinary one (bitmap · hash · GIN · clustered …) · a prefix length (MySQL) · a non-default NULL ordering or operator class (PostgreSQL) · a collation different from the column's (PostgreSQL · SQLite) · other state or storage attributes (disabled · `IGNORE_DUP_KEY` · a fill factor on SQL Server; invisible · compressed · partitioned on Oracle). When you select a locked index, a one-line note under the grid names what the editor cannot keep — for example "the editor cannot keep: included columns". To change such an index, do it yourself in an editor. When the index attributes could not be read, every index read from the server is rename / remove only.
- **Not read for indexes** — the tablespace, PostgreSQL `NULLS NOT DISTINCT` and SQL Server data compression are not read and such an index is not locked, so these are back to the default when the editor creates the index again. On SQLite, an index that SQLite made itself for a `UNIQUE` or `PRIMARY KEY` constraint (`sqlite_autoindex_…`) is not listed under Indexes; SQLite does not let such an index be dropped.
- **Views** — only the name and the comments (view and column; Oracle · PostgreSQL · SQL Server) can be changed; columns, types and the definition cannot. `WITH CHECK OPTION` is shown read only in the Options section. Renaming a view is marked as a warning because objects that use it may stop working; the number of such objects is not shown. A SQLite view can be renamed only when `tbledit.sqlite_rebuild` is on (see SQLite under Limits).
- **Partitions** (Oracle · PostgreSQL · MySQL · MariaDB) — the Partitions section appears for a partitioned table and for a new table. Each row is a partition name and its bound; the method and key are the **Partition by** row of the Options section (for example `RANGE (yr)`), set only when the table is created. You can add a partition (always at the end), drop one and rename one (Oracle · PostgreSQL). Dropping a partition deletes its rows: it is marked as dangerous and the preview shows how many rows that partition holds; the object backup keeps the definition only, not the rows. SQL Server partitions are shown read only; SQLite has none.
- Not in this version: splitting · merging · exchanging partitions · editing SQL Server partitions · MariaDB sequences.

## Setting

All of these are in **Settings → Explorer**. The defaults are the behaviour described above.

| Key | Default | Meaning |
|---|---|---|
| `tbledit.enabled` | On | **Off** = the Edit Structure and New Table commands do nothing; the status bar says "The table editor is turned off (tbledit.enabled)" |
| `tbledit.fold_names` | On | **On** = new names follow the database's default case (Oracle upper, PostgreSQL lower; wrap a name in double quotes to keep it as typed) · **Off** = always as typed |
| `tbledit.add_row` | At the end | Where **Add** puts the new row: **At the end** · **After the selected row** (only MySQL can place a column in the middle) |
| `tbledit.on_failure` | Keep | After an apply that stopped: **Keep** = the edits that were not applied stay in the tab · **Discard** = the structure is read from the server again and those edits are dropped |
| `tbledit.risk_check` | On | Counts NULL rows, values in dropped columns and duplicate keys before the preview. **Off** = no counts. Always on for production connections |
| `tbledit.prod` | Allow | **Allow** = edit production connections with the production guards (confirmation, backup) · **Deny (read-only)** = structure editing is turned off on production connections |
| `tbledit.sqlite_rebuild` | Off | **On** = on SQLite, changes that `ALTER TABLE` cannot make are applied by re-creating the table in one transaction (verified, rolled back on any mismatch — see Limits) · **Off** = such changes stay blocked |
| `tbledit.index_name` | `{table}_{columns}_{unique?u:}index` | Name template for new indexes: `{table}` = table name · `{columns}` = column names joined with `_` · `{unique?A:B}` = A for a unique index, otherwise B. Any other text is kept as it is. Empty = the default template. A change applies to the indexes you add after it, also in tabs that are already open |

Not settings (always on): the table is read from the server again right before applying, statements run one at a time and stop at the first error (a SQLite re-creation runs as one transaction instead), tables are never dropped and re-created (except a SQLite re-creation you turned on), and the risk checks always run on production connections.
