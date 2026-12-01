# Screenshot index (wiki + homepage)

Captured 2026-10-07 on Windows · English UI · light theme · SQLite demo database (`departments` · `employees` · `customers` · `products` · `orders` · `order_items` · 2 views) · Release build · window 1280×800.
Full-window shots are 1280×831 with the window shadow trimmed; `detail-*` files are close-ups cut from the same shots.

Recaptured 2026-12-01 on Windows (headless · Debug build · same demo schema, larger data · main window 1280×800 without the OS title bar): main-window · import-window · settings-window · object-explorer-details · object-explorer-filter · variables-window · transaction-log · table-editor · memory-window · sessions-window · run-status-card · detail-run-status-card · bookmarks · outline · project-explorer · project-explorer-filter · find-in-files · output-tab. The other files are still the 2026-10-07 shots (license-window is kept because its device code is masked by hand).

| File | Wiki page | English caption (for the homepage) |
|---|---|---|
| main-window.png | Home | The main window: object explorer, SQL editor and the result grid with column type badges |
| run-status-card.png | — (homepage) | Every run shows a status card with rows, time and transfer size |
| detail-run-status-card.png | Home | Run status card close-up |
| sessions-window.png | Home | Sessions window: shared and private connections per server |
| detail-column-type-badges.png | Home | Two-letter type badges on result columns (AZ text · 09 number · DT date · ID identifier) |
| object-explorer-filter.png | Explorers-and-Filters | Type to filter the object explorer; matches and their parent folders stay |
| object-explorer-details.png | Explorers-and-Filters | Object details panel: keys, indexes and columns of the selected table |
| find-in-files.png | Explorers-and-Filters | Find in Files with a scope box and per-file matches |
| goto-anything-files.png | Goto-Anything | Ctrl+P fuzzy file search across open tabs, recent files and project folders |
| goto-anything-commands.png | Goto-Anything | `>` runs any command by name |
| goto-anything-symbols.png | Goto-Anything | `@` jumps to statements and objects in the current script |
| code-completion.png | — (homepage) | Context-aware code completion |
| detail-completion-popup.png | Code-Completion-and-Outline | Completion popup with a detail card (table, type, NOT NULL) |
| outline.png | Code-Completion-and-Outline | Outline panel lists statements and objects in the script |
| data-editing.png | — (homepage) | Edit result cells like a spreadsheet; changes are applied safely, one row per statement |
| detail-edited-cells.png | Data-Editing | Edited cells are highlighted until you apply them |
| result-condition-bar.png | Data-Editing | Condition bar: type a WHERE condition and press Enter to re-query |
| result-value-filter.png | — (homepage) | Excel-style value filter on any column |
| detail-value-filter-popup.png | Data-Editing | Value filter popup close-up |
| result-filter-chips.png | — (homepage) | Active filters as chips |
| detail-filter-chips.png | Data-Editing | Filter chips close-up |
| object-links-card.png | — (homepage) | Ctrl + hover on a name shows the object card |
| detail-object-link-card.png | Object-Links | Object link card with Reveal in Object Explorer and Copy Description |
| output-tab.png | Output-Tab | Output tab collects per-statement results and server messages |
| project-explorer.png | Project-Workspace | Project explorer: open files and project folders |
| project-explorer-filter.png | Project-Workspace | Project file filter backed by the same index as Ctrl+P |
| sql-format-preview.png | SQL-Formatting | Format preview tab: a one-line query formatted by the built-in formatter |
| transaction-log.png | Transaction-Log | Transaction log: statements, duration, rows, result and transaction |
| variables-window.png | Variables | Variables window: name, type, value and scope (tab · shared · global) |
| variables-run.png | Variables | Variables declared with `VAR` used as bind variables |
| bookmarks.png | Bookmarks | Bookmarks panel and gutter mnemonics |
| memory-window.png | Large-Files-and-Limits | Memory window: usage by area, group subtotals and change markers |
| settings-window.png | Settings | Preferences: search any setting, see its key and default |
| license-window.png | License | License window (machine code and request code are masked in the image) |
| import-window.png | Bulk-Import-Export | Import Data: target table, header row, column mapping, batch size and file preview |

| result-header-card.png | — (homepage) | Hover a result column header to see its source column, type and description |
| detail-result-header-card.png | Data-Editing | Result column header card close-up |
| table-editor.png | Table-Editor | Table editor: columns grid with a new (`+`) and a changed (`*`) row and the live DDL preview (captured 2026-11-27 on Linux · headless Debug build · SQLite demo file · 1280×800) |

All planned screens are captured.
