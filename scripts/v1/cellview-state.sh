#!/usr/bin/env bash
# V1 cellview-state — 값 창 상태 전환 뒤에도 글이 그대로인가(T-555 2단계 · e95b692d = 값 글을 본문으로 옮기고 필요할 때 되찾음 · 12-11).
#   위험 = NULL/빈/16진수로 바꿨다 돌아오면 글이 사라지거나 옛 값으로 돌아감 → 상태를 바꿀 때마다 `cellview.save`(값 바이트) = 원본인지 본다.
#   SQLite 파일 DB(격리 홈 · 실서버 0) · 헤드리스 · 키·마우스 주입 0 · 클립보드 0. 편집 가능 결과(기본 키 표 조회)와 읽기 전용 결과(UNION) 둘 다.
#   a 글 값 열기 → save = 원본          b null:null → dump null=Null → null:value → save = 원본(되찾음)
#   c null:empty → null:value → save = 원본   d mode:hex → mode:text → save = 원본   e 값 상태에서 null:value 다시 → save = 원본
#   f 한글 섞인 여러 줄 값으로 a~e   g 이진(BLOB) = dump mode=Hex bytes=n · mode:text → mode:hex 뒤 save = 원본 바이트
#   h NULL 셀 = null=Null → null:value → save = 빈 글
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/cs-*; W=$(v1_m "$V1_OUT")
v1_home en
DB="$V1_HOME/d.sqlite"
python3 - "$DB" "$V1_OUT" <<'PY'
import sqlite3, sys, os
db, out = sys.argv[1], sys.argv[2]
v = "hello world value 12345"
h = "가나다 첫 줄 abc\n둘째 줄 — 한글 섞임 😀\n셋째 줄 끝"
b = bytes([0x00, 0xFF, 0x10, 0x41, 0x7F, 0x80, 0x0A, 0x0D]) * 4
c = sqlite3.connect(db)
c.execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT, h TEXT, b BLOB, n TEXT)")
c.execute("INSERT INTO t VALUES (1, ?, ?, ?, NULL)", (v, h, b)); c.commit(); c.close()
open(os.path.join(out, "cs-exp-v.bin"), "wb").write(v.encode())
open(os.path.join(out, "cs-exp-h.bin"), "wb").write(h.encode())
open(os.path.join(out, "cs-exp-b.bin"), "wb").write(b)
print(len(b))
PY
v1_cli conn add lite "sqlite:$(v1_m "$DB")" -d sqlite --no-prompt >/dev/null
printf 'SELECT id, v, h, b, n FROM t;\n' > "$V1_OUT/cs-q-ed.sql"
printf 'SELECT id, v, h, b, n FROM t UNION ALL SELECT id, v, h, b, n FROM t WHERE 0;\n' > "$V1_OUT/cs-q-ro.sql"
C="@connected:"; EX="${C}@after:%d:file.exit,${C}@after:%d:toolbar.pick:project.exit_skip"
ex() { printf "$EX" "$1" "$(($1 + 500))"; }
# 글 값 한 칸의 a~e — <태그> <쿼리> <열>
txt() { local tag=$1 q=$2 col=$3 t=4000 c p
  c="open:$W/$q,${C}@after:1500:run.all,${C}@after:$t:cellview.open:0;$col"
  add() { t=$((t + 700)); c="$c,${C}@after:$t:$1"; }
  add "cellview.dump:$W/cs-$tag-d0.txt"; add "cellview.save:$W/cs-$tag-a.bin"
  add "cellview.null:null"; add "cellview.dump:$W/cs-$tag-d1.txt"; add "cellview.null:value"; add "cellview.save:$W/cs-$tag-b.bin"
  add "cellview.null:empty"; add "cellview.dump:$W/cs-$tag-d2.txt"; add "cellview.null:value"; add "cellview.save:$W/cs-$tag-c.bin"
  add "cellview.mode:hex"; add "cellview.dump:$W/cs-$tag-d3.txt"; add "cellview.mode:text"; add "cellview.save:$W/cs-$tag-d.bin"
  add "cellview.null:value"; add "cellview.save:$W/cs-$tag-e.bin"; add "cellview.dump:$W/cs-$tag-d4.txt"
  v1_gui "cs-$tag" "$c,$(ex $((t + 800)))" 40 lite
  expect_not "$tag-no-panic" "$V1_OUT/cs-$tag.stderr" "panicked"; }
for kind in ed ro; do
  txt "$kind-v" "cs-q-$kind.sql" 1
  txt "$kind-h" "cs-q-$kind.sql" 2
  # g 이진 · h NULL
  c="open:$W/cs-q-$kind.sql,${C}@after:1500:run.all,${C}@after:4000:cellview.open:0;3,${C}@after:4700:cellview.dump:$W/cs-$kind-g1.txt,${C}@after:5400:cellview.mode:text,${C}@after:6100:cellview.dump:$W/cs-$kind-g2.txt,${C}@after:6800:cellview.mode:hex,${C}@after:7500:cellview.dump:$W/cs-$kind-g3.txt,${C}@after:8200:cellview.save:$W/cs-$kind-g.bin"
  c="$c,${C}@after:9000:cellview.open:0;4,${C}@after:9700:cellview.dump:$W/cs-$kind-h1.txt,${C}@after:10400:cellview.null:value,${C}@after:11100:cellview.save:$W/cs-$kind-h.bin,${C}@after:11800:cellview.dump:$W/cs-$kind-h2.txt"
  v1_gui "cs-$kind-gh" "$c,$(ex 12600)" 40 lite
  expect_not "$kind-gh-no-panic" "$V1_OUT/cs-$kind-gh.stderr" "panicked"
done
same() { if cmp -s "$V1_OUT/$2" "$V1_OUT/$3"; then v1_pass "$1"; else v1_failmsg "$1" "$2 $(wc -c < "$V1_OUT/$2" 2>/dev/null || echo 없음)B ≠ $3 $(wc -c < "$V1_OUT/$3" | tr -d " ")B"; fi; }
for kind in ed ro; do
  want=$([ $kind = ed ] && echo true || echo false)
  expect "$kind-editable-$want" "$V1_OUT/cs-$kind-v-d0.txt" "editable=$want"
  for x in v h; do
    p="$kind-$x"
    expect "$p-a-opened-text" "$V1_OUT/cs-$p-d0.txt" "mode=Text null=Value"
    same "$p-a-save-original" "cs-$p-a.bin" "cs-exp-$x.bin"
    expect "$p-b-null-state" "$V1_OUT/cs-$p-d1.txt" "null=Null"
    same "$p-b-back-to-value-original" "cs-$p-b.bin" "cs-exp-$x.bin"
    expect "$p-c-empty-state" "$V1_OUT/cs-$p-d2.txt" "null=Empty"
    same "$p-c-back-to-value-original" "cs-$p-c.bin" "cs-exp-$x.bin"
    expect "$p-d-hex-mode" "$V1_OUT/cs-$p-d3.txt" "mode=Hex"
    same "$p-d-hex-text-original" "cs-$p-d.bin" "cs-exp-$x.bin"
    same "$p-e-reselect-value-original" "cs-$p-e.bin" "cs-exp-$x.bin"
    expect "$p-e-still-value" "$V1_OUT/cs-$p-d4.txt" "mode=Text null=Value"
  done
  n=$(wc -c < "$V1_OUT/cs-exp-b.bin" | tr -d " ")
  expect "$kind-g-blob-opens-hex" "$V1_OUT/cs-$kind-g1.txt" "mode=Hex"
  expect "$kind-g-blob-bytes-$n" "$V1_OUT/cs-$kind-g1.txt" "bytes=$n "
  expect "$kind-g-text-mode-switched" "$V1_OUT/cs-$kind-g2.txt" "mode=Text"
  expect "$kind-g-back-to-hex" "$V1_OUT/cs-$kind-g3.txt" "mode=Hex"
  expect "$kind-g-bytes-kept-$n" "$V1_OUT/cs-$kind-g3.txt" "bytes=$n "
  same "$kind-g-save-original-bytes" "cs-$kind-g.bin" "cs-exp-b.bin"
  expect "$kind-h-null-cell" "$V1_OUT/cs-$kind-h1.txt" "null=Null"
  expect "$kind-h-to-value" "$V1_OUT/cs-$kind-h2.txt" "null=Value"
  expect_eq "$kind-h-save-empty" "$({ wc -c < "$V1_OUT/cs-$kind-h.bin" 2>/dev/null || echo 없음; } | tr -d " ")" "0"
done
rm -rf "$V1_HOME"; V1_HOME=""
v1_done
