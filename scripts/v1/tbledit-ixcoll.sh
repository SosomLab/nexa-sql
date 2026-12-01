#!/usr/bin/env bash
# V1 tbledit-ixcoll — 구조 편집기의 인덱스 콜레이션 읽기·쓰기(T-525 · 12-01). SQLite 파일 DB(실서버 0 · 격리 홈 안 파일).
#   ① 콜레이션이 있는 기존 인덱스 = 잠기지 않고 컬럼 칸에 `name COLLATE NOCASE`로 읽힌다(종전 = 콜레이션 사유로 잠금)
#   ② 새 인덱스 컬럼 칸에 `name collate nocase desc`를 넣으면 문장 = `CREATE INDEX … (name COLLATE nocase DESC)`
#   ③ 적용 뒤 다시 읽어도 같은 글 · 다른 접속(nsql CLI)에서 본 인덱스 정의에 COLLATE가 있다
#   키·마우스 주입 0 · 판정 = `tbledit.dump:` 글.
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
DB="$(v1_m "$V1_HOME")/t.sqlite"
v1_cli conn add lite "sqlite:$DB" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE item (id INTEGER NOT NULL, name TEXT);\nCREATE INDEX item_ix1 ON item (name COLLATE NOCASE);\n' | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
W=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/xc-*.txt
C="@connected:@after"
v1_gui tbledit-ixcoll "$C:2500:tbledit.open:main.item,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:indexes,$C:8300:tbledit.dump:$W/xc-a.txt,\
$C:8500:tbledit.add,$C:8600:tbledit.set:1:0=item_ix2,$C:8700:tbledit.set:1:2=name collate nocase desc\, id,$C:8900:tbledit.dump:$W/xc-b.txt,\
$C:9100:tbledit.apply_now,$C:12300:tbledit.section:indexes,$C:12600:tbledit.dump:$W/xc-c.txt,$C:13000:file.exit,$C:13500:toolbar.pick:project.exit_skip" 35 lite
printf "SELECT sql FROM sqlite_master WHERE name = 'item_ix2';\n" | "$V1_NSQL" run -c lite --no-prompt - > "$V1_OUT/xc-cli.txt" 2>&1
expect "a-existing-read-with-collation" "$V1_OUT/xc-a.txt" "name COLLATE NOCASE"
expect_not "a-existing-not-locked-by-collation" "$V1_OUT/xc-a.txt" "a collation"
expect "b-create-stmt" "$V1_OUT/xc-b.txt" "(name COLLATE nocase DESC, id)"
expect "c-reloaded-clean" "$V1_OUT/xc-c.txt" "dirty=false can_apply=false"
expect "c-reloaded-row" "$V1_OUT/xc-c.txt" "item_ix2"
expect "c-cli-sees-collate" "$V1_OUT/xc-cli.txt" "COLLATE nocase DESC"
expect_not "no-panic" "$V1_OUT/tbledit-ixcoll.stderr" "panicked"
v1_done
