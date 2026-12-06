#!/usr/bin/env bash
# V1 tbledit-options — 구조 편집기 2단계 저장 옵션(docs/132 §4 · S-2): SQLite 파일 DB(실서버 0 · 격리 홈 안 파일).
#   ① 옵션 섹션 = 서버에서 읽은 값(STRICT 테이블 = true) ② 기존 테이블의 새 테이블 전용 옵션 = 잠금(고쳐도 변경 없음)
#   ③ 새 테이블에서 STRICT 켜기 = CREATE TABLE … STRICT → 적용 → 다른 접속(nsql CLI)에서 그 글이 보인다 → 다시 읽은 옵션 = true
#   ④ 옵션 섹션에는 행 추가가 없다 ⑤ 테이블 이름 변경 적용 뒤 새 이름으로 다시 읽힌다. 키·마우스 주입 0 · 판정 = `tbledit.dump:` 글.
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
DB="$(v1_m "$V1_HOME")/o.sqlite"
v1_cli conn add lite "sqlite:$DB" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE s1 (id INTEGER PRIMARY KEY, name TEXT) STRICT;\nCREATE TABLE p1 (id INTEGER, name TEXT);\n' | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
W=$(v1_m "$V1_OUT")
C="@connected:@after"
v1_gui tbledit-options "$C:2500:tbledit.open:main.s1,$C:6300:tbledit.notice_ok,$C:7500:tbledit.section:options,$C:7700:tbledit.dump:$W/a.txt,\
$C:7800:tbledit.set:1:1=false,$C:7900:tbledit.toggle:1:1,$C:8000:tbledit.add,$C:8200:tbledit.dump:$W/b.txt,\
$C:8400:tbledit.open:main.p1,$C:9900:tbledit.section:options,$C:10100:tbledit.dump:$W/c.txt,\
$C:10300:tbledit.new:main,$C:10500:tbledit.name:o2,$C:10600:tbledit.add,$C:10700:tbledit.set:0:0=id,$C:10800:tbledit.set:0:1=INTEGER,$C:10900:tbledit.toggle:0:2,\
$C:11000:tbledit.section:options,$C:11100:tbledit.toggle:1:1,$C:11300:tbledit.dump:$W/d.txt,\
$C:11500:tbledit.apply_now,$C:14500:tbledit.section:options,$C:14700:tbledit.dump:$W/e.txt,\
$C:14900:tbledit.open:main.p1,$C:16400:tbledit.name:p9,$C:16600:tbledit.dump:$W/f.txt,$C:16800:tbledit.apply_now,$C:19800:tbledit.dump:$W/g.txt,$C:20100:file.exit" 50 lite
# ① 읽기: 행 = 능력표의 옵션 둘(WITHOUT ROWID · STRICT) · STRICT 테이블은 true.
expect "read-section" "$V1_OUT/a.txt" "table=main.s1 new=false loaded=true dirty=false can_apply=false section=options rows=2"
expect "read-without-rowid" "$V1_OUT/a.txt" "row|0||WITHOUT ROWID|false|Can be set for a new table only"
expect "read-strict" "$V1_OUT/a.txt" "row|1||STRICT|true|Can be set for a new table only"
# ② 잠금: 값 넣기 · 토글 · 행 추가가 전부 무시된다(변경 없음 · 행 수 그대로).
expect "locked-clean" "$V1_OUT/b.txt" "dirty=false can_apply=false section=options rows=2"
expect "locked-value" "$V1_OUT/b.txt" "row|1||STRICT|true|"
expect_not "locked-no-block" "$V1_OUT/b.txt" "blocked|"
# 옵션이 없는 테이블 = false.
expect "plain-strict-off" "$V1_OUT/c.txt" "row|1||STRICT|false|"
# ③ 새 테이블: STRICT를 켜면 CREATE 꼬리에 실린다 → 적용 → 다시 읽은 값 = true.
expect "new-create-strict" "$V1_OUT/d.txt" "stmt|Safe|CREATE TABLE main.o2 (     id INTEGER NOT NULL ) STRICT"
expect "new-applied" "$V1_OUT/e.txt" "table=main.o2 new=false loaded=true dirty=false"
expect "new-reread-strict" "$V1_OUT/e.txt" "row|1||STRICT|true|"
sql=$(printf "SELECT sql FROM sqlite_master WHERE name = 'o2';\n" | "$V1_NSQL" run -c lite --no-prompt -f tsv - 2>/dev/null | tr '\n' ' ')
case "$sql" in *STRICT*) v1_pass "db-o2-strict";; *) v1_failmsg "db-o2-strict" "sqlite_master.sql = $sql";; esac
# ⑤ 테이블 이름 변경을 적용한 뒤 = 새 이름으로 다시 읽힌다(12-06 · 종전 = 옛 이름으로 읽어 미저장으로 남았다).
expect "rename-stmt" "$V1_OUT/f.txt" "ALTER TABLE main.p1 RENAME TO p9"
expect "rename-reloaded-clean" "$V1_OUT/g.txt" "table=main.p9 new=false loaded=true dirty=false can_apply=false"
expect_eq "exit-0" "$(cat "$V1_OUT/tbledit-options.exit")" "0"
v1_done
