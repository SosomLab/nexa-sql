#!/usr/bin/env bash
# V1 grid-generated — 그리드 편집에서 생성(계산) 컬럼 칸은 잠긴다(T-537 · 12-02).
#   종전: 칸이 편집되는 것처럼 보이고 적용하면 서버 오류(`cannot UPDATE generated column`)로 전체 롤백.
#   SQLite 파일 DB(격리 홈 · 실서버 0) · 키·마우스 주입 0 · 판정 = 상태줄 · `grid.dump` · 다른 접속(CLI)에서 본 값.
#   g1 생성 컬럼 칸(gv · gs) 편집 = 거절(ok=false) · 미적용 편집 없음
#   g2 보통 컬럼(t) 편집 → 적용 = 성공 · 서버 값이 바뀌고 STORED 생성 컬럼이 다시 계산됨
#   g3 행 복제 → 적용 = INSERT에 생성 컬럼이 실리지 않아 성공(행 3개)
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/gg-*.txt
printf "CREATE TABLE gen_t (id INTEGER PRIMARY KEY, t TEXT, gv INTEGER GENERATED ALWAYS AS (id * 2) VIRTUAL, gs TEXT GENERATED ALWAYS AS (t || '!') STORED);\nINSERT INTO gen_t (id, t) VALUES (1,'a');\nINSERT INTO gen_t (id, t) VALUES (2,'b');\n" > "$V1_OUT/gg-mk.sql"
v1_cli run -c lite --no-prompt "$(v1_m "$V1_OUT/gg-mk.sql")" >/dev/null
printf 'SELECT * FROM gen_t\n' > "$V1_OUT/gg-q.sql"
printf 'SELECT id, t, gv, gs FROM gen_t ORDER BY id;\n' > "$V1_OUT/gg-chk.sql"
W=$(v1_m "$V1_OUT")
C="@connected:@after"
v1_gui gg "@connected:open:$W/gg-q.sql,$C:1500:run.all,\
$C:4300:grid.edit.set:0;2;9,$C:4500:status.dump:$W/gg-1a.txt,$C:4700:grid.edit.set:0;3;x,$C:4900:status.dump:$W/gg-1b.txt,$C:5100:grid.dump:$W/gg-1g.txt,\
$C:5400:grid.edit.set:0;1;zz,$C:5600:status.dump:$W/gg-2a.txt,$C:5800:grid.edit.cmd:row.save,$C:8300:status.dump:$W/gg-2s.txt,$C:8500:grid.dump:$W/gg-2g.txt,\
$C:8800:grid.edit.cmd:row.dup,$C:9100:grid.edit.cmd:row.save,$C:11600:status.dump:$W/gg-3s.txt,$C:11800:grid.dump:$W/gg-3g.txt,$C:12200:file.exit,$C:12700:toolbar.pick:project.exit_skip" 35 lite
v1_cli run -c lite --no-prompt "$(v1_m "$V1_OUT/gg-chk.sql")" > "$V1_OUT/gg-cli.txt" 2>&1
expect "g1-virtual-cell-rejected" "$V1_OUT/gg-1a.txt" "Generated (computed) column"
expect "g1-stored-cell-rejected" "$V1_OUT/gg-1b.txt" "Generated (computed) column"
expect "g1-nothing-pending" "$V1_OUT/gg-1g.txt" "dirty=false"
expect "g2-plain-cell-accepted" "$V1_OUT/gg-2a.txt" "grid.edit.set 0,1 ok=true"
expect_not "g2-apply-no-failure" "$V1_OUT/gg-2s.txt" "failed"
expect "g2-clean-after-apply" "$V1_OUT/gg-2g.txt" "dirty=false"
expect "g2-server-stored-recomputed" "$V1_OUT/gg-cli.txt" "zz!"
expect_not "g3-insert-no-failure" "$V1_OUT/gg-3s.txt" "failed"
expect "g3-clean-after-insert" "$V1_OUT/gg-3g.txt" "dirty=false"
expect_eq "g3-three-rows" "$(grep -c '!' "$V1_OUT/gg-cli.txt" 2>/dev/null)" "3"
expect_not "no-panic" "$V1_OUT/gg.stderr" "panicked"
v1_done
