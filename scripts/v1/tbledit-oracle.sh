#!/usr/bin/env bash
# V1 tbledit-oracle — 테이블 구조 편집기 · 생성 DDL · 그리드의 Oracle 실서버 판정(T-525 · T-528 · T-537 · 12-05 · 사용자 "오라클 DB를 통해서 테스트").
#   프로필 = env NSQL_ORACLE_PROFILE(실제 이름은 저장소에 쓰지 않는다 · 익명화) · 없으면 SKIP · 운영 표식(TYPE=PRD)이면 SKIP(접속하지 않음).
#   R1 기본 왕복 = 열기 → 컬럼 추가 → 적용 → 이름 바꾸기 + 타입 바꾸기(`MODIFY`) → 적용 → 새 테이블 만들기
#   R2 컬럼 이름 바꾸기 ↔ 인덱스 · 체크 제약 = 내림차순 인덱스(서버가 이름 바꾸기를 `ORA-00900`으로 거절 · 19c)는 앞에서 지우고 뒤에서
#      다시 만든다 · 보통 인덱스 · 체크 제약은 문장 없이 서버가 따라간다 · 2차 = 이름 바꾸기 + 그 인덱스의 컬럼 고치기
#   R3 인덱스 = 새 유일 인덱스 · 코멘트 칸(Oracle은 인덱스 코멘트가 없다) · 옵션 칸
#   R4 가상 컬럼 = 구조 편집기 잠금(G) · 생성 DDL에 식 · 그리드 칸 잠금 + 보통 칸 편집 적용
#   임시 객체 = NSQLT_OE · NSQLT_OE2 · NSQLT_OX · NSQLT_OV(이름을 적어 `DROP TABLE … PURGE` · 와일드카드 없음) → 끝에 남은 수 0 · 휴지통 0 대조.
#   ★ 정리는 격리 홈 삭제보다 앞(explorer-size-zero와 같은 규칙) · 중간에 죽어도 EXIT trap이 같은 정리를 한다.
#   덤프에는 실제 스키마 이름이 들어 있어 판정이 통과하면 지운다(실패 때만 남긴다 · V1_KEEP_DUMP=1이면 늘 남김) · 키·마우스 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_ORACLE_PROFILE
PROF=$NSQL_ORACLE_PROFILE
row=$(v1_cli conn list | awk -v n="$PROF" '$1==n')
[ -n "$row" ] || { echo "SKIP $V1_NAME 프로필 없음(env NSQL_ORACLE_PROFILE)"; exit 0; }
echo "$row" | awk '{print $3}' | grep -qi prd && { echo "SKIP $V1_NAME 운영 표식 프로필 — 접속하지 않음"; exit 0; }
v1_home en 1
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/ot-*
W=$(v1_m "$V1_OUT"); C="@connected:@after"
TABLES="NSQLT_OE NSQLT_OE2 NSQLT_OX NSQLT_OV"
IN_LIST="'NSQLT_OE','NSQLT_OE2','NSQLT_OX','NSQLT_OV'"
# 한 문장 → 마지막 값 한 줄(접속 안내 줄 = 주소가 있어 판정 밖으로).
sql() { printf '%s\n' "$1" | timeout 60 "$V1_NSQL" run -c "$PROF" --no-prompt -f tsv - 2> "$V1_OUT/ot-sql.err" | grep -v '^접속\|^Connected\|^Connect\|^Oracle Thin' | tail -n 1; }
# 파일 실행 → 결과 글(접속 안내 줄 제외).
runf() { timeout 120 "$V1_NSQL" run -c "$PROF" --no-prompt -f tsv "$(v1_m "$1")" 2>&1 | grep -v '^접속\|^Connected\|^Connect\|^Oracle Thin' > "$2"; }
LEFT=""; BIN=""; CLEANED=0
drop_tmp() {
  [ "$CLEANED" = 0 ] || return 0
  [ -d "${V1_HOME:-/nonexistent}" ] || unset NSQL_HOME
  local t
  for t in $TABLES; do sql "DROP TABLE $t PURGE;" >/dev/null; done
  LEFT=$(sql "SELECT COUNT(*) FROM user_tables WHERE table_name IN ($IN_LIST);")
  BIN=$(sql "SELECT COUNT(*) FROM user_recyclebin WHERE original_name IN ($IN_LIST);")
  [ "$LEFT" = 0 ] && [ "$BIN" = 0 ] || echo "WARN $V1_NAME 임시 테이블 정리 확인 필요(남은 수=$LEFT · 휴지통=$BIN)"
  CLEANED=1
}
trap drop_tmp EXIT
SC=$(sql "SELECT USER FROM dual;")
[ -n "$SC" ] || { echo "SKIP $V1_NAME 접속 실패 · $(head -c 200 "$V1_OUT/ot-sql.err" | tr '\n' ' ')"; CLEANED=1; v1_done; }
PRE=$(sql "SELECT COUNT(*) FROM user_tables WHERE table_name IN ($IN_LIST);")
[ "$PRE" = 0 ] || { echo "SKIP $V1_NAME 같은 이름의 테이블이 이미 있음($PRE) — 건드리지 않음"; CLEANED=1; v1_done; }
cat > "$V1_OUT/ot-mk.sql" <<'SQL'
CREATE TABLE NSQLT_OE (id NUMBER(10) NOT NULL, name VARCHAR2(20));
CREATE INDEX NSQLT_OE_I1 ON NSQLT_OE (name);
CREATE TABLE NSQLT_OX (id NUMBER(10) NOT NULL, name VARCHAR2(20), qty NUMBER(10), CONSTRAINT NSQLT_OX_PK PRIMARY KEY (id), CONSTRAINT NSQLT_OX_CK CHECK (qty > 0));
CREATE INDEX NSQLT_OX_I1 ON NSQLT_OX (name, qty);
CREATE INDEX NSQLT_OX_I2 ON NSQLT_OX (qty DESC);
COMMENT ON COLUMN NSQLT_OX.qty IS 'quantity';
CREATE TABLE NSQLT_OV (id NUMBER(10) NOT NULL, t VARCHAR2(20), gv NUMBER GENERATED ALWAYS AS (id * 2) VIRTUAL, CONSTRAINT NSQLT_OV_PK PRIMARY KEY (id));
INSERT INTO NSQLT_OV (id, t) VALUES (1, 'a');
INSERT INTO NSQLT_OV (id, t) VALUES (2, 'b');
COMMIT;
SQL
runf "$V1_OUT/ot-mk.sql" "$V1_OUT/ot-mk.txt"
expect_not "mk-no-error" "$V1_OUT/ot-mk.txt" "ORA-"
OPEN="$C:5000:tbledit.notice_ok,$C:7200:tbledit.notice_ok"
EXIT_AT() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }

# ── R1 기본 왕복 ────────────────────────────────────────────────────────────────────────────────────
v1_gui ot-r1 "$C:3000:tbledit.open:$SC.NSQLT_OE,$OPEN,$C:9000:tbledit.section:columns,$C:9300:tbledit.dump:$W/ot-r1-a.txt,\
$C:9500:tbledit.add,$C:9600:tbledit.set:2:0=QTY,$C:9700:tbledit.set:2:1=NUMBER(10),$C:9900:tbledit.dump:$W/ot-r1-b.txt,\
$C:10100:tbledit.apply_now,$C:17000:tbledit.section:columns,$C:17300:tbledit.dump:$W/ot-r1-c.txt,\
$C:17500:tbledit.set:1:0=TITLE,$C:17700:tbledit.set:1:1=VARCHAR2(40),$C:17900:tbledit.dump:$W/ot-r1-d.txt,\
$C:18100:tbledit.apply_now,$C:25000:tbledit.section:columns,$C:25300:tbledit.dump:$W/ot-r1-e.txt,$C:25500:tbledit.section:indexes,$C:25800:tbledit.dump:$W/ot-r1-ei.txt,\
$C:26000:tbledit.new:$SC,$C:26200:tbledit.name:NSQLT_OE2,$C:26300:tbledit.add,$C:26400:tbledit.set:0:0=ID,$C:26500:tbledit.set:0:1=NUMBER(10),$C:26600:tbledit.toggle:0:2,\
$C:26800:tbledit.dump:$W/ot-r1-f.txt,$C:27000:tbledit.apply_now,$C:33000:tbledit.dump:$W/ot-r1-g.txt,$C:33200:log.dump:$W/ot-r1-log.txt,$(EXIT_AT 33600)" 70 "$PROF"
printf "SELECT column_name || ':' || data_type || ':' || data_length || ':' || nullable FROM user_tab_columns WHERE table_name = 'NSQLT_OE' ORDER BY column_id;\nSELECT 'ix:' || index_name || ':' || column_name FROM user_ind_columns WHERE table_name = 'NSQLT_OE';\nSELECT 'oe2:' || column_name || ':' || nullable FROM user_tab_columns WHERE table_name = 'NSQLT_OE2';\n" > "$V1_OUT/ot-r1-q.sql"
runf "$V1_OUT/ot-r1-q.sql" "$V1_OUT/ot-r1-cli.txt"
expect "r1-a-loaded" "$V1_OUT/ot-r1-a.txt" "new=false loaded=true dirty=false can_apply=false section=columns rows=2"
expect "r1-a-row" "$V1_OUT/ot-r1-a.txt" "row|1||NAME|VARCHAR2(20)|N||"
expect "r1-b-add-stmt" "$V1_OUT/ot-r1-b.txt" ".NSQLT_OE ADD (QTY NUMBER(10))"
expect "r1-c-applied-clean" "$V1_OUT/ot-r1-c.txt" "dirty=false can_apply=false section=columns rows=3"
expect "r1-c-row" "$V1_OUT/ot-r1-c.txt" "row|2||QTY|NUMBER(10)|N||"
expect "r1-d-rename-stmt" "$V1_OUT/ot-r1-d.txt" ".NSQLT_OE RENAME COLUMN NAME TO TITLE"
expect "r1-d-modify-stmt" "$V1_OUT/ot-r1-d.txt" ".NSQLT_OE MODIFY (TITLE VARCHAR2(40))"
expect "r1-e-applied-clean" "$V1_OUT/ot-r1-e.txt" "dirty=false can_apply=false section=columns rows=3"
expect "r1-e-row" "$V1_OUT/ot-r1-e.txt" "row|1||TITLE|VARCHAR2(40)|N||"
expect "r1-e-index-follows" "$V1_OUT/ot-r1-ei.txt" "NSQLT_OE_I1|N|TITLE|"
expect "r1-f-create-stmt" "$V1_OUT/ot-r1-f.txt" ".NSQLT_OE2 ("
expect "r1-g-created" "$V1_OUT/ot-r1-g.txt" ".NSQLT_OE2 new=false loaded=true dirty=false"
expect "r1-cli-title" "$V1_OUT/ot-r1-cli.txt" "TITLE:VARCHAR2:40:Y"
expect "r1-cli-qty" "$V1_OUT/ot-r1-cli.txt" "QTY:NUMBER:22:Y"
expect "r1-cli-index" "$V1_OUT/ot-r1-cli.txt" "ix:NSQLT_OE_I1:TITLE"
expect "r1-cli-oe2" "$V1_OUT/ot-r1-cli.txt" "oe2:ID:N"
expect_not "r1-no-ora" "$V1_OUT/ot-r1-log.txt" "ORA-"
expect_not "r1-no-panic" "$V1_OUT/ot-r1.stderr" "panicked"

# ── R2 이름 바꾸기 ↔ 인덱스 · 체크 제약 ─────────────────────────────────────────────────────────────
printf "SELECT 'ic:' || index_name || ':' || column_position || ':' || column_name || ':' || descend FROM user_ind_columns WHERE table_name = 'NSQLT_OX' ORDER BY index_name, column_position;\nSELECT 'ck:' || constraint_name || ':' || search_condition_vc FROM user_constraints WHERE table_name = 'NSQLT_OX' AND constraint_name = 'NSQLT_OX_CK';\nSELECT 'cm:' || column_name || ':' || comments FROM user_col_comments WHERE table_name = 'NSQLT_OX' AND comments IS NOT NULL;\nSELECT 'ux:' || index_name || ':' || uniqueness FROM user_indexes WHERE table_name = 'NSQLT_OX' ORDER BY index_name;\n" > "$V1_OUT/ot-r2-q.sql"
# 내림차순 인덱스의 식(`column_expression` = LONG이라 이어 붙일 수 없다 → 따로 조회 · 그 줄에 새 이름이 있는지만 본다).
printf "SELECT index_name, column_expression FROM user_ind_expressions WHERE table_name = 'NSQLT_OX';\n" > "$V1_OUT/ot-r2-qe.sql"
v1_gui ot-r2a "$C:3000:tbledit.open:$SC.NSQLT_OX,$OPEN,$C:9000:tbledit.section:columns,$C:9300:tbledit.set:2:0=AMOUNT,\
$C:9600:tbledit.section:keys,$C:9800:tbledit.dump:$W/ot-r2-ak.txt,$C:10000:tbledit.section:indexes,$C:10200:tbledit.dump:$W/ot-r2-a.txt,\
$C:10400:tbledit.apply_now,$C:18000:tbledit.section:indexes,$C:18300:tbledit.dump:$W/ot-r2-b.txt,$C:18500:tbledit.section:keys,$C:18800:tbledit.dump:$W/ot-r2-bk.txt,\
$C:19000:log.dump:$W/ot-r2a-log.txt,$(EXIT_AT 19400)" 55 "$PROF"
runf "$V1_OUT/ot-r2-q.sql" "$V1_OUT/ot-r2-cli1.txt"
runf "$V1_OUT/ot-r2-qe.sql" "$V1_OUT/ot-r2-exp1.txt"
v1_gui ot-r2b "$C:3000:tbledit.open:$SC.NSQLT_OX,$OPEN,$C:9000:tbledit.section:columns,$C:9300:tbledit.set:2:0=CNT,\
$C:9600:tbledit.section:indexes,$C:9800:tbledit.set:0:2=NAME\, ID,$C:10000:tbledit.dump:$W/ot-r2-c.txt,\
$C:10200:tbledit.apply_now,$C:18000:tbledit.section:indexes,$C:18300:tbledit.dump:$W/ot-r2-d.txt,$C:18500:log.dump:$W/ot-r2b-log.txt,$(EXIT_AT 18900)" 55 "$PROF"
runf "$V1_OUT/ot-r2-q.sql" "$V1_OUT/ot-r2-cli2.txt"
runf "$V1_OUT/ot-r2-qe.sql" "$V1_OUT/ot-r2-exp2.txt"
expect "r2-a-desc-index-dropped" "$V1_OUT/ot-r2-a.txt" "DROP INDEX $SC.NSQLT_OX_I2"
expect "r2-a-rename-stmt" "$V1_OUT/ot-r2-a.txt" ".NSQLT_OX RENAME COLUMN QTY TO AMOUNT"
expect "r2-a-desc-index-recreated" "$V1_OUT/ot-r2-a.txt" "CREATE INDEX $SC.NSQLT_OX_I2 ON $SC.NSQLT_OX (AMOUNT DESC)"
expect_not "r2-a-plain-index-untouched" "$V1_OUT/ot-r2-a.txt" "INDEX $SC.NSQLT_OX_I1"
expect_not "r2-a-check-untouched" "$V1_OUT/ot-r2-a.txt" "CONSTRAINT NSQLT_OX_CK"
expect "r2-a-cells-follow" "$V1_OUT/ot-r2-a.txt" "NSQLT_OX_I1|N|NAME, AMOUNT|"
expect "r2-ak-key-col-follows" "$V1_OUT/ot-r2-ak.txt" "NSQLT_OX_CK|CHECK|AMOUNT|"
expect "r2-b-reloaded-clean" "$V1_OUT/ot-r2-b.txt" "dirty=false can_apply=false"
expect "r2-b-desc-reread" "$V1_OUT/ot-r2-b.txt" "NSQLT_OX_I2|N|AMOUNT DESC|"
expect "r2-bk-check-reread" "$V1_OUT/ot-r2-bk.txt" "NSQLT_OX_CK|CHECK|AMOUNT|"
expect "r2-cli1-plain-follows" "$V1_OUT/ot-r2-cli1.txt" "ic:NSQLT_OX_I1:2:AMOUNT:ASC"
expect "r2-cli1-desc-follows" "$V1_OUT/ot-r2-exp1.txt" 'AMOUNT'
expect "r2-cli1-check-follows" "$V1_OUT/ot-r2-cli1.txt" 'ck:NSQLT_OX_CK:""AMOUNT"">0'
expect "r2-cli1-comment-kept" "$V1_OUT/ot-r2-cli1.txt" "cm:AMOUNT:quantity"
expect "r2-c-recreate-new-name" "$V1_OUT/ot-r2-c.txt" "CREATE INDEX $SC.NSQLT_OX_I1 ON $SC.NSQLT_OX (NAME, ID)"
expect "r2-c-desc-recreate-new-name" "$V1_OUT/ot-r2-c.txt" "CREATE INDEX $SC.NSQLT_OX_I2 ON $SC.NSQLT_OX (CNT DESC)"
expect_not "r2-c-no-old-name" "$V1_OUT/ot-r2-c.txt" "(AMOUNT"
expect "r2-d-reloaded-clean" "$V1_OUT/ot-r2-d.txt" "dirty=false can_apply=false"
expect "r2-cli2-index-cols" "$V1_OUT/ot-r2-cli2.txt" "ic:NSQLT_OX_I1:2:ID:ASC"
expect "r2-cli2-desc" "$V1_OUT/ot-r2-exp2.txt" 'CNT'
expect "r2-cli2-check" "$V1_OUT/ot-r2-cli2.txt" 'ck:NSQLT_OX_CK:""CNT"">0'
expect_not "r2a-no-ora" "$V1_OUT/ot-r2a-log.txt" "ORA-"
expect_not "r2b-no-ora" "$V1_OUT/ot-r2b-log.txt" "ORA-"
expect_not "r2a-no-panic" "$V1_OUT/ot-r2a.stderr" "panicked"
expect_not "r2b-no-panic" "$V1_OUT/ot-r2b.stderr" "panicked"

# ── R3 인덱스 = 새 유일 인덱스 · 코멘트 칸 · 옵션 칸 ─────────────────────────────────────────────────
v1_gui ot-r3 "$C:3000:tbledit.open:$SC.NSQLT_OX,$OPEN,$C:9000:tbledit.section:indexes,$C:9300:tbledit.set:0:3=note,$C:9500:tbledit.dump:$W/ot-r3-m.txt,\
$C:9700:tbledit.set:0:4=WHERE (ID > 0),$C:9900:tbledit.dump:$W/ot-r3-o.txt,\
$C:10100:tbledit.add,$C:10200:tbledit.set:2:0=NSQLT_OX_U,$C:10300:tbledit.set:2:2=ID\, NAME,$C:10400:tbledit.toggle:2:1,$C:10600:tbledit.dump:$W/ot-r3-b.txt,\
$C:10800:tbledit.apply_now,$C:17500:tbledit.section:indexes,$C:17800:tbledit.dump:$W/ot-r3-c.txt,$C:18000:log.dump:$W/ot-r3-log.txt,$(EXIT_AT 18400)" 55 "$PROF"
runf "$V1_OUT/ot-r2-q.sql" "$V1_OUT/ot-r3-cli.txt"
expect "r3-m-comment-not-taken" "$V1_OUT/ot-r3-m.txt" "dirty=false"
expect "r3-o-filter-not-taken" "$V1_OUT/ot-r3-o.txt" "dirty=false"
expect "r3-b-unique-stmt" "$V1_OUT/ot-r3-b.txt" "CREATE UNIQUE INDEX $SC.NSQLT_OX_U ON $SC.NSQLT_OX (ID, NAME)"
expect "r3-c-reloaded-clean" "$V1_OUT/ot-r3-c.txt" "dirty=false can_apply=false"
expect "r3-c-row" "$V1_OUT/ot-r3-c.txt" "NSQLT_OX_U|Y|ID, NAME|"
expect "r3-cli-unique" "$V1_OUT/ot-r3-cli.txt" "ux:NSQLT_OX_U:UNIQUE"
expect_not "r3-no-ora" "$V1_OUT/ot-r3-log.txt" "ORA-"
expect_not "r3-no-panic" "$V1_OUT/ot-r3.stderr" "panicked"

# ── R4 가상 컬럼 = 구조 편집기 잠금 · 생성 DDL · 그리드 ────────────────────────────────────────────
printf 'SELECT * FROM NSQLT_OV ORDER BY id\n' > "$V1_OUT/ot-r4-q.sql"
v1_gui ot-r4 "$C:3000:tbledit.open:$SC.NSQLT_OV,$OPEN,$C:9000:tbledit.section:columns,$C:9300:tbledit.dump:$W/ot-r4-t.txt,$C:9500:tbledit.set:2:1=NUMBER(5),$C:9700:tbledit.dump:$W/ot-r4-t2.txt,\
$C:9900:file.close_tab,$C:10300:open:$W/ot-r4-q.sql,$C:11500:run.all,\
$C:15500:grid.edit.set:0;2;9,$C:15700:status.dump:$W/ot-r4-1a.txt,$C:15900:grid.dump:$W/ot-r4-1g.txt,\
$C:16200:grid.edit.set:0;1;zz,$C:16400:status.dump:$W/ot-r4-2a.txt,$C:16600:grid.edit.cmd:row.save,$C:21000:status.dump:$W/ot-r4-2s.txt,$C:21200:grid.dump:$W/ot-r4-2g.txt,\
$C:21400:run.commit,$C:23500:log.dump:$W/ot-r4-log.txt,$(EXIT_AT 23900)" 60 "$PROF"
printf "SELECT 'v:' || id || ':' || t || ':' || gv FROM NSQLT_OV ORDER BY id;\n" > "$V1_OUT/ot-r4-chk.sql"
runf "$V1_OUT/ot-r4-chk.sql" "$V1_OUT/ot-r4-cli.txt"
timeout 120 "$V1_NSQL" cat -c "$PROF" gen ddl NSQLT_OV > "$V1_OUT/ot-r4-ddl.txt" 2>&1
expect "r4-t-virtual-locked" "$V1_OUT/ot-r4-t.txt" "clocked|2|G"
expect "r4-t-expr-shown" "$V1_OUT/ot-r4-t.txt" 'row|2||GV|NUMBER|N|"ID"*2|'
expect "r4-t2-type-edit-rejected" "$V1_OUT/ot-r4-t2.txt" "dirty=false"
expect "r4-ddl-virtual-expr" "$V1_OUT/ot-r4-ddl.txt" '"GV" NUMBER GENERATED ALWAYS AS ("ID"*2) VIRTUAL'
expect "r4-g1-virtual-cell-rejected" "$V1_OUT/ot-r4-1a.txt" "Generated (computed) column"
expect "r4-g1-nothing-pending" "$V1_OUT/ot-r4-1g.txt" "dirty=false"
expect "r4-g2-plain-cell-accepted" "$V1_OUT/ot-r4-2a.txt" "grid.edit.set 0,1 ok=true"
expect_not "r4-g2-apply-no-failure" "$V1_OUT/ot-r4-2s.txt" "failed"
expect "r4-g2-clean-after-apply" "$V1_OUT/ot-r4-2g.txt" "dirty=false"
expect "r4-cli-row-updated" "$V1_OUT/ot-r4-cli.txt" "v:1:zz:2"
expect "r4-cli-other-row-kept" "$V1_OUT/ot-r4-cli.txt" "v:2:b:4"
expect_not "r4-no-ora" "$V1_OUT/ot-r4-log.txt" "ORA-"
expect_not "r4-no-panic" "$V1_OUT/ot-r4.stderr" "panicked"

# ── 정리(격리 홈 삭제보다 앞) + 남은 수 대조 ────────────────────────────────────────────────────────
drop_tmp; trap - EXIT
expect_eq "cleanup-no-table-left" "$LEFT" "0"
expect_eq "cleanup-recyclebin-clean" "$BIN" "0"
if [ "$_v1_fail" = 0 ] && [ "${V1_KEEP_DUMP:-0}" != 1 ]; then rm -f "$V1_OUT"/ot-*; fi
v1_done
