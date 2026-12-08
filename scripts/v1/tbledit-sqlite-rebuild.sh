#!/usr/bin/env bash
# V1 tbledit-sqlite-rebuild — SQLite 테이블 재생성(docs/132 §8 · S-6): SQLite 파일 DB(실서버 0 · 격리 홈 안 파일).
#   ① 설정 켬 + 타입 변경 = 재생성 계획(문장 목록 · 막힘 없음) → 적용 → 새 타입 · 행 · 자식 행(ON DELETE CASCADE) · 인덱스 · 뷰 유지
#   ② 편집기가 재현하지 못하는 기능(CHECK)이 있는 테이블 = 거절(막힘 유지 · 사유)
#   ③ 다시 만든 뷰가 깨지는 변경(뷰가 쓰는 컬럼의 이름 변경 + 타입 변경) = 실행기가 전부 되돌림 → 원본 그대로 · 편집은 남는다
#   ⑤ 뷰 이름 변경 = 지우고 새 이름으로 다시 만든다 · 다른 뷰가 기대면 거절
#   ④ 설정 끔(기본) = 종전처럼 "재생성 필요"로 막힌다. 키·마우스 주입 0 · 판정 = `tbledit.dump:` 글 + 다른 접속(nsql CLI)의 조회.
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
DB="$(v1_m "$V1_HOME")/r.sqlite"
v1_cli conn add lite "sqlite:$DB" -d sqlite --no-prompt >/dev/null
q() { printf '%s\n' "$1" | "$V1_NSQL" run -c lite --no-prompt -f tsv - 2>/dev/null | tr '\n' ' '; }
printf '%s\n' \
  "CREATE TABLE parent (id INTEGER PRIMARY KEY);" \
  "CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT NOT NULL, qty TEXT, pid INTEGER REFERENCES parent(id) ON DELETE CASCADE);" \
  "CREATE INDEX item_name ON item (name);" \
  "CREATE VIEW item_v AS SELECT id, name FROM item;" \
  "CREATE TABLE sub (item_id INTEGER REFERENCES item(id) ON DELETE CASCADE, note TEXT);" \
  "INSERT INTO parent VALUES (1);" \
  "INSERT INTO item VALUES (1, 'a', '10', 1), (2, 'b', '20', 1), (3, 'c', NULL, NULL);" \
  "INSERT INTO sub VALUES (1, 'x'), (2, 'y');" \
  "CREATE TABLE chk (id INTEGER, n INTEGER CHECK (n > 0));" \
  "CREATE TABLE t2 (id INTEGER, a TEXT);" \
  "CREATE VIEW t2_v AS SELECT a FROM t2;" \
  "INSERT INTO t2 VALUES (1, 'k');" \
  "CREATE VIEW dv AS SELECT id FROM t2;" \
  "CREATE VIEW dv2 AS SELECT id FROM dv;" | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
W=$(v1_m "$V1_OUT")
C="@connected:@after"
# ④ 먼저 설정 끔(기본): 타입 변경 = 막힘 · 문장 없음.
v1_gui off "$C:2500:tbledit.open:main.item,$C:6300:tbledit.notice_ok,$C:7500:tbledit.set:2:1=INTEGER,$C:7800:tbledit.dump:$W/off.txt,$C:8100:file.exit" 40 lite
expect "off-blocked" "$V1_OUT/off.txt" "blocked|NeedsRebuild|qty"
expect_not "off-no-rebuild" "$V1_OUT/off.txt" "rebuild|"
expect_not "off-no-stmt" "$V1_OUT/off.txt" "stmt|"
# 설정 켬.
v1_set "tbledit.sqlite_rebuild=on"
v1_gui on "$C:2500:tbledit.open:main.item,$C:6300:tbledit.notice_ok,$C:7500:tbledit.set:2:1=INTEGER,$C:7800:tbledit.dump:$W/a.txt,\
$C:8000:tbledit.apply_now,$C:11000:tbledit.dump:$W/b.txt,$C:11050:tbledit.set:2:1=TEXT,$C:11150:tbledit.dump:$W/b2.txt,\
$C:11200:tbledit.open:main.chk,$C:12700:tbledit.set:1:1=TEXT,$C:13000:tbledit.dump:$W/c.txt,\
$C:13200:tbledit.open:main.t2,$C:14700:tbledit.set:1:0=b,$C:14800:tbledit.set:1:1=INTEGER,$C:15100:tbledit.dump:$W/d.txt,\
$C:15300:tbledit.apply_now,$C:18300:tbledit.dump:$W/e.txt,$C:18600:file.exit" 50 lite
# ① 계획: 재생성 문장 목록 · 막힘 없음.
expect "plan-rebuild" "$V1_OUT/a.txt" "rebuild|on"
expect_not "plan-not-blocked" "$V1_OUT/a.txt" "blocked|NeedsRebuild"
expect "plan-create" "$V1_OUT/a.txt" "stmt|Warn|CREATE TABLE item__nsql_new ("
expect "plan-copy" "$V1_OUT/a.txt" 'stmt|Warn|INSERT INTO "item__nsql_new" (id, name, qty, pid) SELECT id, name, qty, pid FROM "item"'
expect "plan-drop-view" "$V1_OUT/a.txt" 'stmt|Warn|DROP VIEW "item_v"'
expect "plan-rename" "$V1_OUT/a.txt" 'stmt|Warn|ALTER TABLE "item__nsql_new" RENAME TO "item"'
expect "plan-index-verbatim" "$V1_OUT/a.txt" "stmt|Warn|CREATE INDEX item_name ON item (name)"
expect "plan-view-verbatim" "$V1_OUT/a.txt" "stmt|Warn|CREATE VIEW item_v AS SELECT id, name FROM item"
# 적용 뒤: 다시 읽은 편집기 = 깨끗 · 새 타입.
expect "applied-clean" "$V1_OUT/b.txt" "table=main.item new=false loaded=true dirty=false can_apply=false"
expect "applied-type" "$V1_OUT/b.txt" "row|2||qty|INTEGER|"
# 다시 만든 테이블도 또 재생성할 수 있다(지어 붙인 제약 이름이 새 테이블에 박히지 않는다 · 12-06).
expect "again-rebuild" "$V1_OUT/b2.txt" "rebuild|on"
expect_not "again-not-refused" "$V1_OUT/b2.txt" "rebuild|refused"
# DB: 타입 · 행 · 자식 행 · 인덱스 · 뷰 · 외래 키 규칙 · 임시 테이블 없음.
sql=$(q "SELECT sql FROM sqlite_master WHERE name = 'item';")
case "$sql" in *"qty INTEGER"*"ON DELETE CASCADE"*) v1_pass "db-item-sql";; *) v1_failmsg "db-item-sql" "$sql";; esac
case "$sql" in *CONSTRAINT*) v1_failmsg "db-item-no-synthetic-names" "$sql";; *) v1_pass "db-item-no-synthetic-names";; esac
expect_eq "db-item-rows" "$(q "SELECT COUNT(*) || '/' || SUM(qty) FROM item;" | tr -d ' ' | sed 's/.*)//')" "3/30"
expect_eq "db-sub-rows-kept" "$(q "SELECT 'n=' || COUNT(*) FROM sub;" | grep -o 'n=[0-9][0-9]*')" "n=2"
expect_eq "db-index-view-kept" "$(q "SELECT 'n=' || COUNT(*) FROM sqlite_master WHERE name IN ('item_name', 'item_v');" | grep -o 'n=[0-9][0-9]*')" "n=2"
expect_eq "db-view-opens" "$(q "SELECT 'n=' || COUNT(*) FROM item_v;" | grep -o 'n=[0-9][0-9]*')" "n=3"
expect_eq "db-no-temp" "$(q "SELECT 'n=' || COUNT(*) FROM sqlite_master WHERE name LIKE '%__nsql_new';" | grep -o 'n=[0-9][0-9]*')" "n=0"
# ② CHECK가 있는 테이블 = 거절 · 막힘 유지.
expect "refused-feature" "$V1_OUT/c.txt" "rebuild|refused|Feature(\"CHECK\")"
expect "refused-blocked" "$V1_OUT/c.txt" "blocked|NeedsRebuild|n"
expect_not "refused-no-stmt" "$V1_OUT/c.txt" "stmt|"
# ③ 뷰가 깨지는 변경 = 전부 되돌림: 원본 정의 · 행 · 뷰 그대로 · 편집은 남는다.
expect "break-plan" "$V1_OUT/d.txt" "rebuild|on"
expect "break-kept-dirty" "$V1_OUT/e.txt" "table=main.t2 new=false loaded=true dirty=true"
sql=$(q "SELECT sql FROM sqlite_master WHERE name = 't2';")
case "$sql" in *"a TEXT"*) v1_pass "db-t2-unchanged";; *) v1_failmsg "db-t2-unchanged" "$sql";; esac
expect_eq "db-t2-view-opens" "$(q "SELECT 'n=' || COUNT(*) FROM t2_v;" | grep -o 'n=[0-9][0-9]*')" "n=1"
expect_eq "db-t2-no-temp" "$(q "SELECT 'n=' || COUNT(*) FROM sqlite_master WHERE name LIKE '%__nsql_new';" | grep -o 'n=[0-9][0-9]*')" "n=0"
expect_eq "exit-0" "$(cat "$V1_OUT/on.exit")" "0"
# ⑤ 뷰 이름 변경(132 §6 · SQLite에는 ALTER VIEW RENAME이 없다): 지우고 새 이름으로 다시 만든다 → 새 이름으로 다시 읽힌다 ·
#    다른 뷰가 기대는 뷰는 거절(막힘 유지).
v1_gui vw "$C:2500:tbledit.open_view:main.t2_v,$C:6300:tbledit.notice_ok,$C:7500:tbledit.name:t2_w,$C:7800:tbledit.dump:$W/v1.txt,\
$C:8000:tbledit.apply_now,$C:11000:tbledit.dump:$W/v2.txt,\
$C:11200:tbledit.open_view:main.dv,$C:12700:tbledit.name:dw,$C:13000:tbledit.dump:$W/v3.txt,$C:13300:file.exit" 40 lite
expect "view-plan" "$V1_OUT/v1.txt" "rebuild|on"
expect "view-drop" "$V1_OUT/v1.txt" 'stmt|Warn|DROP VIEW "t2_v"'
expect "view-create" "$V1_OUT/v1.txt" 'stmt|Warn|CREATE VIEW "t2_w" AS SELECT a FROM t2'
expect "view-reloaded" "$V1_OUT/v2.txt" "table=main.t2_w new=false loaded=true dirty=false can_apply=false"
expect_eq "db-view-renamed" "$(q "SELECT 'n=' || GROUP_CONCAT(name) FROM sqlite_master WHERE name IN ('t2_v', 't2_w');" | grep -o 'n=[a-z0-9_,]*' | tail -1)" "n=t2_w"
expect_eq "db-view-new-opens" "$(q "SELECT 'n=' || COUNT(*) FROM t2_w;" | grep -o 'n=[0-9][0-9]*')" "n=1"
expect "view-dep-refused" "$V1_OUT/v3.txt" 'rebuild|refused|Feature("a dependent view")'
expect "view-dep-blocked" "$V1_OUT/v3.txt" "blocked|NeedsRebuild|dv"
expect_eq "view-exit-0" "$(cat "$V1_OUT/vw.exit")" "0"
# ⑥ 재생성 + 테이블 이름 변경(T-525 · 12-08 · 종전 = 거절): 타입 변경과 이름 변경을 함께 → 계획 맨 끝에 새 이름으로 RENAME →
#    적용 뒤 새 이름으로 다시 읽힌다 · 행 · 자식 외래 키 · 뷰 · 인덱스가 새 이름을 따라간다 · 옛 이름 없음.
v1_gui rn "$C:2500:tbledit.open:main.item,$C:6300:tbledit.notice_ok,$C:7500:tbledit.set:2:1=TEXT,$C:7600:tbledit.name:item2,$C:7900:tbledit.dump:$W/r1.txt,\
$C:8100:tbledit.apply_now,$C:11500:tbledit.dump:$W/r2.txt,$C:11800:file.exit" 40 lite
expect "rn-plan-rebuild" "$V1_OUT/r1.txt" "rebuild|on"
expect_not "rn-not-refused" "$V1_OUT/r1.txt" "rebuild|refused"
expect "rn-plan-final-rename" "$V1_OUT/r1.txt" 'ALTER TABLE "item" RENAME TO "item2"'
expect "rn-applied-clean" "$V1_OUT/r2.txt" "table=main.item2 new=false loaded=true dirty=false can_apply=false"
expect "rn-applied-type" "$V1_OUT/r2.txt" "row|2||qty|TEXT|"
expect_eq "db-rn-names" "$(q "SELECT 'n=' || GROUP_CONCAT(name) FROM (SELECT name FROM sqlite_master WHERE name IN ('item', 'item2') ORDER BY name);" | grep -o 'n=[a-z0-9_,]*' | tail -1)" "n=item2"
expect_eq "db-rn-rows" "$(q "SELECT 'n=' || COUNT(*) FROM item2;" | grep -o 'n=[0-9][0-9]*')" "n=3"
expect_eq "db-rn-sub-rows" "$(q "SELECT 'n=' || COUNT(*) FROM sub;" | grep -o 'n=[0-9][0-9]*')" "n=2"
sql=$(q "SELECT sql FROM sqlite_master WHERE name = 'sub';")
case "$sql" in *item2*) v1_pass "db-rn-child-fk-follows";; *) v1_failmsg "db-rn-child-fk-follows" "$sql";; esac
expect_eq "db-rn-view-opens" "$(q "SELECT 'n=' || COUNT(*) FROM item_v;" | grep -o 'n=[0-9][0-9]*')" "n=3"
expect_eq "db-rn-index" "$(q "SELECT 'n=' || COUNT(*) FROM sqlite_master WHERE name = 'item_name' AND tbl_name = 'item2';" | grep -o 'n=[0-9][0-9]*')" "n=1"
expect_eq "db-rn-no-temp" "$(q "SELECT 'n=' || COUNT(*) FROM sqlite_master WHERE name LIKE '%__nsql_new';" | grep -o 'n=[0-9][0-9]*')" "n=0"
expect_eq "rn-exit-0" "$(cat "$V1_OUT/rn.exit")" "0"
v1_done
