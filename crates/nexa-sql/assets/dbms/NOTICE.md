# DBMS icons — sources, licenses and trademark notice (2026-10-04 · decision: ship all 173 with this notice)

> The 173 PNG images in this folder × 2 themes (light/dark) × 2 sizes (64/20) are used **only to show on screen which product a connection points to** (server headers in the object explorer, connection rows).
> The original working folder is `dbms-icons/` on the developer's machine (collected sources `sources/<id>/`, the log of download URLs `sources/fetch-log.json`, the product table `manifest.json`, and the regeneration tools `tools/`). Only the resulting PNG files are kept in this repository.
> Decision (2026-10-04): **ship all 173 with this notice**. Section 3 below lists follow-up checks. If a rights holder asks, the image in question is replaced with a self-made composition (a tile in the product's main color + a database cylinder + the product name or abbreviation).

## 1. Trademarks

The product names and logos shown here are **trademarks or registered trademarks of their respective owners**. Nexa SQL is not affiliated with, or endorsed by, those companies. The logos are used only as **nominative use** — to tell the user which product they are connected to — and are not used for marketing, store images or the product icon.

## 2. License by source (by large image · 173 in total)

| Source | Count | File license | Required notice | Ids |
|---|---|---|---|---|
| devicon | 27 | MIT | Include the MIT copyright and permission notice in distributions | mysql sqlserver postgresql mariadb firebird supabase vitess yugabytedb clickhouse sparksql sqlite rocksdb realm redis memcached mongodb couchbase couchdb cosmosdb firestore dynamodb consul cassandra neo4j elasticsearch prometheus firebase |
| simple-icons | 19 (+ 33 white marks used as small images) | CC0 1.0 | None (trademark notice in section 1) | saphana sqlanywhere maxdb interbase gaussdb polardb spanner bigquery cloudsql doris druid crate filemaker parquet etcd bigtable opensearch splunk fauna |
| Wikimedia Commons | 20 | **Differs per file** (mostly PD-textlogo, with trademark conditions) | Check each file page · attribute the author where required | sybase teradata informix ingres vertica netezza tibero altibase redshift azuresql pinot kylin hive access berkeleydb ignite riak hbase accumulo solr |
| GitHub organization avatars | 73 | **Not stated** (works and trademarks of each organization) | — | Entries in `manifest.json` whose `large.source` is `https://github.com/…` |
| Official site images and favicons | 14 | **Not stated** (works and trademarks of each company) | — | dameng gbase actianzen synapse fabric alloydb sqlce dbase foxpro keydb geode extremedb kvrocks nebulagraph |
| Self-made composition (main-color tile + database cylinder + product name text) | 20 | Self-made | None (the text is the product name = a trademark · section 1) | oracle db2 kingbase aurora rds impala hsqldb derby leveldb csv garnet timesten documentdb keyspaces neptune iris cache odbc jdbc generic |

- Small images (20 px): 90 = main-color tile + abbreviation (self-made) · 50 = the large image scaled down · 33 = simple-icons white marks (CC0).
- The text in self-made compositions was rasterized into the images with macOS fonts (Arial Black/Bold/Narrow Bold); no font files are distributed.
- Compositions of a company logo + product name caption whose company logo is not from simple-icons (CC0): 4 Microsoft favicons (synapse · fabric · sqlce · foxpro) · 1 Google gradient (alloydb) · 1 Actian logo (actianzen) · 2 GitHub avatars (KxSystems · marklogic) · 1 devicon (firestore).

### 2-1. devicon MIT notice (for inclusion in distributions · source = `LICENSE` in the devicon repository · checked 2026-11-24 · D-539)

```text
devicon — https://github.com/devicons/devicon

The MIT License (MIT)

Copyright (c) 2015 konpa

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## 3. Follow-up checks

1. **73 GitHub organization avatars** — works of each organization with no license stated. Nominative use is common practice in this field (DBeaver, DataGrip and others), but it is not permission to redistribute. This is the largest group.
2. **14 official site images and favicons** — same as above. Of these, the 4 compositions captioned with the Microsoft company logo may conflict with Microsoft's brand guidelines (no altering or combining the logo).
3. **20 Wikimedia Commons files** — Commons accepts only free files, but logos are usually "PD-textlogo + trademark"; the license of each file has to be checked one by one through the `wm` URLs in `fetch-log.json`.
4. **Logo alterations** — inverting lightness for the dark theme, adding a white tile behind a logo, and cropping are prohibited by some companies' brand guidelines (those of Oracle, Microsoft, IBM, SAP, AWS and Google are strict, as the source READMEs advise). Most of these products use self-made compositions or simple-icons marks, so the risk is low.
5. **devicon MIT** — permitted, but the notice in section 2-1 must be included in distributions (the app's "About" or the third-party notices file of the installers). For now it lives in this file in the repository (inclusion in the installers = follow-up · [33](../../../../docs/33-distribution-and-packaging.md)) · confirm the original copyright line of section 2-1.


- On a rights holder's request: replace the image of that id with a self-made composition (the `L` table in `~/Desktop/dbms-icons/tools/build.py` → regenerate → replace `assets/dbms/{light,dark}/{64,20}/<id>.png`) and update the table above.
