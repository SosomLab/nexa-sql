#!/usr/bin/env bash
# V1 cellview-jpeg — 값 창이 JPEG 이진 값을 그림으로 여는가(T-237 · 기저 + 프로그레시브 SOF2 · 12-30).
#   위험 = 프로그레시브 JPEG 가 "지원하지 않음" 오류로 16진수에 머묾(종전) · 기저 경로가 같이 깨짐.
#   SQLite 파일 DB(격리 홈 · 실서버 0) · 헤드리스 · 키·마우스 주입 0 · 클립보드 0.
#   시험 벡터 = ../nexa-ui/crates/nexa-gfx/tests/{base,prog}_*.hex(없으면 SKIP).
#   행마다 `cellview.open` → `cellview.dump` = `mode=Image kind=JPEG bytes=<n> image=<가로>x<세로>` · `err:` 없음.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/cj-*; W=$(v1_m "$V1_OUT")
VEC="$(dirname "$0")/../../../nexa-ui/crates/nexa-gfx/tests"
if [ ! -f "$VEC/prog_c420.hex" ]; then v1_skip "vectors" "nexa-ui 시험 벡터 없음(prog_c420.hex)"; v1_done; exit 0; fi
v1_home en
DB="$V1_HOME/d.sqlite"
# 행 순서 = 기저 4:2:0 · 프로그레시브 4:2:0 · 4:4:4 · 4:2:2 · 회색 · 재시작 표식
pyhere "$DB" "$(v1_m "$VEC")" "$V1_OUT/cj-exp.txt" <<'PY'
import sqlite3, sys, os
db, vec, exp = sys.argv[1], sys.argv[2], sys.argv[3]
names = ["base_c420", "prog_c420", "prog_c444", "prog_c422", "prog_gray", "prog_rst"]
c = sqlite3.connect(db)
c.execute("CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT, data BLOB)")
out = []
for i, n in enumerate(names):
    b = bytes.fromhex("".join(open(os.path.join(vec, n + ".hex")).read().split()))
    sof = 0
    j = 2
    while j + 4 <= len(b):  # 표식을 따라가 SOF0/SOF2 를 찾는다(기대값 = 파일이 말하는 종류 · 크기)
        if b[j] != 0xFF:
            break
        m = b[j + 1]
        ln = (b[j + 2] << 8) | b[j + 3]
        if m in (0xC0, 0xC2):
            sof = m
            h = (b[j + 5] << 8) | b[j + 6]
            w = (b[j + 7] << 8) | b[j + 8]
            break
        j += 2 + ln
    c.execute("INSERT INTO t VALUES (?, ?, ?)", (i + 1, n, b))
    out.append("%s %d %dx%d %s" % (n, len(b), w, h, "prog" if sof == 0xC2 else "base"))
c.commit(); c.close()
open(exp, "w", newline="\n").write("\n".join(out) + "\n")
PY
v1_cli conn add lite "sqlite:$(v1_m "$DB")" -d sqlite --no-prompt >/dev/null
printf 'SELECT id, name, data FROM t ORDER BY id;\n' > "$V1_OUT/cj-q.sql"
C="@connected:"; c="open:$W/cj-q.sql,${C}@after:1500:run.all"; t=3500; r=0
while read -r n _; do
  c="$c,${C}@after:$t:cellview.open:$r;2,${C}@after:$((t + 900)):cellview.dump:$W/cj-$n.txt"; t=$((t + 1600)); r=$((r + 1))
done < "$V1_OUT/cj-exp.txt"
v1_gui cj "$c,${C}@after:$((t + 400)):file.exit,${C}@after:$((t + 900)):toolbar.pick:project.exit_skip" 40 lite
expect_not "no-panic" "$V1_OUT/cj.stderr" "panicked"
# 벡터 종류가 기대대로인가(기저 하나 · 나머지는 프로그레시브) — 벡터가 바뀌어 판정이 헛돌지 않게.
expect_eq "vectors-kind" "$(awk '{printf "%s ", $4}' "$V1_OUT/cj-exp.txt")" "base prog prog prog prog prog "
while read -r n bytes dim kind; do
  expect "$n-$kind-image-$dim" "$V1_OUT/cj-$n.txt" "mode=Image null=Value kind=JPEG bytes=$bytes image=$dim "
  expect_not "$n-no-error" "$V1_OUT/cj-$n.txt" "err:"
  expect_not "$n-no-unsupported-note" "$V1_OUT/cj-$n.txt" "not supported"
done < "$V1_OUT/cj-exp.txt"
expect "prog-c420-is-45x37" "$V1_OUT/cj-prog_c420.txt" "image=45x37"
v1_done
