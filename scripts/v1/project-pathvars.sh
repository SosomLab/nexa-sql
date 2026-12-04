#!/usr/bin/env bash
# V1 project-pathvars — 경로 변수 창(T-172 ① · D-583 ① · docs/73 §4-3): 헤드리스 · 격리 홈 · 입력 주입 0 · 덤프 문자열 대조.
#   a. 자리 없는 변수를 쓰는 프로젝트를 열면 창이 저절로 열린다(`project.ask_path_vars=on`) — 줄 = 정상 · 폴더 없음 · 정의 없음 · 쓰임 수 ·
#      없는 폴더 · `|` 든 경로 = 안내 줄(적용 0) · 있는 폴더 = 자리 탭이 진짜 탭으로 + 대응표 `var:이름` + 프로젝트 파일의 정의 · 글 그대로
#   b. 같은 홈으로 다시 열기 = 물을 것이 없어 창이 안 열린다
#   c. 설정을 끄면 저절로 안 열린다 · 명령 `project.path_vars`로는 열린다(물은 이름 없음)
#   d. 프로젝트 없이 `project.path_vars` = 열리고 줄 0
#   종료 = `file.exit` → "프로젝트 저장?" 물음에 `toolbar.pick:project.exit_skip`. 임시 폴더 = OS 임시 `nsql-v1pv-*`(끝나면 삭제).
. "$(dirname "$0")/../lib/v1.sh"
expect_re() { if grep -qE -- "$3" "$2" 2>/dev/null; then v1_pass "$1"; else v1_failmsg "$1" "/$3/ 없음 · $(head -c 300 "$2" 2>/dev/null | tr '\n' ' ')"; fi; }
ask() { grep -v '^project.ask_path_vars=' "$V1_HOME/settings.conf" > "$V1_HOME/s.tmp"; mv "$V1_HOME/s.tmp" "$V1_HOME/settings.conf"; v1_set "project.ask_path_vars=$1"; }
v1_home en
v1_set "project.autosave=off"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1pv-XXXX")
P="$WK/proj"; DD="$WK/data"; GD="$WK/gd"; ND="$WK/nd"; IH="$WK/home"
mkdir -p "$P" "$DD" "$GD" "$ND/sub" "$IH"
printf 'SELECT 1 AS a FROM dual;\n' > "$DD/a.sql"
printf 'SELECT 2 AS b FROM dual;\n' > "$GD/b.sql"; printf 'SELECT 3 AS c FROM dual;\n' > "$GD/c.sql"
printf 'SELECT 4 AS d FROM dual;\n' > "$ND/sub/d.sql"
PM=$(v1_m "$P"); DDM=$(v1_m "$DD"); GDM=$(v1_m "$GD"); NDM=$(v1_m "$ND"); IHM=$(v1_m "$IH"); O=$(v1_m "$V1_OUT"); WKM=$(v1_m "$WK")
mk() { printf '{"version": 3, "vars": {"DATA": "%s", "GONE": "%s/absent-gone", "IDLE": "%s/absent-idle"}, "folders": [{"path": "."}], "active": 0, "tabs": [{"path": "${var:DATA}/a.sql", "title": "a.sql", "id": 61}, {"path": "${var:GONE}/b.sql", "title": "b.sql", "id": 62}, {"path": "${var:GONE}/c.sql", "title": "c.sql", "id": 63}, {"path": "${var:NOPE}/sub/d.sql", "title": "d.sql", "id": 64}]}\n' "$DDM" "$WKM" "$WKM" > "$P/$1"; }
EXIT="file.exit"; SKIP="toolbar.pick:project.exit_skip"

# ── a. 저절로 열림 → 값 넣기 ─────────────────────────────────────────────────────
ask on; mk a.nsql-project
rm -f "$V1_OUT"/pva*.txt
HOME="$IHM" v1_gui pva "project.load:$PM/a.nsql-project,@after:1800:pathvars.dump:$O/pva0.txt,@after:2000:tabs.dump:$O/pva0-tabs.txt,@after:2200:pathvars.set:GONE=$WKM/no-such-folder,@after:2500:pathvars.dump:$O/pva1.txt,@after:2700:pathvars.set:GONE=$WKM/x|y,@after:3000:pathvars.dump:$O/pva1b.txt,@after:3200:pathvars.set:GONE=$GDM,@after:3900:pathvars.dump:$O/pva2.txt,@after:4100:pathvars.set:NOPE=$NDM,@after:4800:pathvars.dump:$O/pva3.txt,@after:5000:tabs.dump:$O/pva3-tabs.txt,@after:5200:project.save,@after:5700:pathvars.close,@after:5900:pathvars.dump:$O/pva4.txt,@after:6200:$EXIT,@after:6800:$SKIP" 30
cp "$P/a.nsql-project" "$V1_OUT/pva.nsql-project" 2>/dev/null
expect "a-opened-by-itself" "$V1_OUT/pva0.txt" "open=true"
expect "a-asked-names" "$V1_OUT/pva0.txt" "asked=GONE, NOPE"
expect "a-row-ok" "$V1_OUT/pva0.txt" "row DATA|$DDM|OK · used by 1|ok=true"
expect "a-row-no-folder" "$V1_OUT/pva0.txt" "row GONE|$WKM/absent-gone|Folder not found on this PC · used by 2|ok=false"
expect "a-row-unused" "$V1_OUT/pva0.txt" "row IDLE|$WKM/absent-idle|Folder not found on this PC · used by 0|ok=false"
expect "a-row-undefined" "$V1_OUT/pva0.txt" "row NOPE||Not defined · used by 1|ok=false"
expect_re "a-before-placeholder-b" "$V1_OUT/pva0-tabs.txt" '^\*?b\.sql\|.*view=true'
expect "a-bad-folder-note" "$V1_OUT/pva1.txt" "note=Not a folder on this PC: $WKM/no-such-folder"
expect "a-bad-folder-not-applied" "$V1_OUT/pva1.txt" "row GONE|$WKM/absent-gone|Folder not found"
expect "a-bar-note" "$V1_OUT/pva1b.txt" "note=A folder path containing '|' cannot be stored."
expect "a-set-gone" "$V1_OUT/pva2.txt" "row GONE|$GDM|OK - set for this PC · used by 2|ok=true"
expect_re "a-set-gone-note-clear" "$V1_OUT/pva2.txt" '^note=$'
expect "a-set-nope" "$V1_OUT/pva3.txt" "row NOPE|$NDM|OK - set for this PC · used by 1|ok=true"
for f in a b c d; do expect_re "a-tab-$f-real" "$V1_OUT/pva3-tabs.txt" "^\\*?$f\\.sql\\|.*view=false"; done
expect "a-pc-paths-gone" "$V1_HOME/settings.conf" "var:GONE"
expect "a-pc-paths-nope" "$V1_HOME/settings.conf" "var:NOPE"
expect "a-file-keeps-shared-def" "$V1_OUT/pva.nsql-project" "\"GONE\": \"$WKM/absent-gone\""
expect "a-file-keeps-anchor" "$V1_OUT/pva.nsql-project" '"${var:GONE}/b.sql"'
expect "a-file-keeps-undefined-anchor" "$V1_OUT/pva.nsql-project" '"${var:NOPE}/sub/d.sql"'
expect_not "a-file-no-pc-path" "$V1_OUT/pva.nsql-project" "$GDM"
expect "a-closed" "$V1_OUT/pva4.txt" "open=false"

# ── b. 다시 열기 = 물을 것 없음 ───────────────────────────────────────────────────
rm -f "$V1_OUT"/pvb*.txt
HOME="$IHM" v1_gui pvb "project.load:$PM/a.nsql-project,@after:1800:pathvars.dump:$O/pvb0.txt,@after:2000:tabs.dump:$O/pvb0-tabs.txt,@after:2300:$EXIT,@after:2900:$SKIP" 25
expect "b-not-opened" "$V1_OUT/pvb0.txt" "open=false"
expect "b-row-still-ok" "$V1_OUT/pvb0.txt" "row GONE|$GDM|OK - set for this PC · used by 2|ok=true"
expect_re "b-tab-b-real" "$V1_OUT/pvb0-tabs.txt" '^\*?b\.sql\|.*view=false'

# ── c. 설정 끔 = 저절로 안 열림 · 명령으로는 열림 ─────────────────────────────────────
ask off; mk c.nsql-project
rm -f "$V1_OUT"/pvc*.txt
HOME="$IHM" v1_gui pvc "project.load:$PM/c.nsql-project,@after:1800:pathvars.dump:$O/pvc0.txt,@after:2000:log.dump:$O/pvc0-log.txt,@after:2200:project.path_vars,@after:2800:pathvars.dump:$O/pvc1.txt,@after:3100:$EXIT,@after:3700:$SKIP" 25
expect "c-off-not-opened" "$V1_OUT/pvc0.txt" "open=false"
expect "c-off-rows-still-listed" "$V1_OUT/pvc0.txt" "row GONE|$WKM/absent-gone|Folder not found on this PC · used by 2|ok=false"
expect "c-log-line-kept" "$V1_OUT/pvc0-log.txt" "path variables without a folder on this PC"
expect "c-command-opens" "$V1_OUT/pvc1.txt" "open=true"
expect_re "c-command-no-asked" "$V1_OUT/pvc1.txt" '^asked=$'

# ── d. 프로젝트 없이 ───────────────────────────────────────────────────────────
rm -f "$V1_OUT"/pvd*.txt
HOME="$IHM" v1_gui pvd "@after:1200:project.path_vars,@after:1800:pathvars.dump:$O/pvd0.txt,@after:2100:$EXIT" 20
expect "d-opens-without-project" "$V1_OUT/pvd0.txt" "open=true"
expect_not "d-no-rows" "$V1_OUT/pvd0.txt" "row "

rm -rf "$WK"
v1_done
