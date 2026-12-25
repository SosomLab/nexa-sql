#!/usr/bin/env bash
# V1 project-pathvars — 경로 변수 창(T-172 ① · D-583 ① · docs/73 §4-3): 헤드리스 · 격리 홈 · 입력 주입 0 · 덤프 문자열 대조.
#   a. 자리 없는 변수를 쓰는 프로젝트를 열면 창이 저절로 열린다(`project.ask_path_vars=on`) — 줄 = 정상 · 폴더 없음 · 정의 없음 · 쓰임 수 ·
#      없는 폴더 · `|` 든 경로 = 안내 줄(적용 0) · 있는 폴더 = 자리 탭이 진짜 탭으로 + 대응표 `var:이름` + 프로젝트 파일의 정의 · 글 그대로
#   b. 같은 홈으로 다시 열기 = 물을 것이 없어 창이 안 열린다
#   c. 설정을 끄면 저절로 안 열린다 · 명령 `project.path_vars`로는 열린다(물은 이름 없음)
#   d. 프로젝트 없이 `project.path_vars` = 열리고 줄 0
#   e. 프로젝트 파일의 정의(T-172 ②): `pathvars.define:이름=글` = 정의 없이 쓰이던 변수를 정의 → 자리 탭이 진짜 탭 · 파일 `vars`에 적힘 ·
#      쓰이는 정의의 자리 바꾸기 · 지우기 = 거절(안내 줄) · 이름 꼴 오류 · 쓰이지 않는 정의 = 넣고 지움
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
HOME="$IHM" USERPROFILE="$IHM" v1_gui pva "project.load:$PM/a.nsql-project,@after:1800:pathvars.dump:$O/pva0.txt,@after:2000:tabs.dump:$O/pva0-tabs.txt,@after:2200:pathvars.set:GONE=$WKM/no-such-folder,@after:2500:pathvars.dump:$O/pva1.txt,@after:2700:pathvars.set:GONE=$WKM/x|y,@after:3000:pathvars.dump:$O/pva1b.txt,@after:3200:pathvars.set:GONE=$GDM,@after:3900:pathvars.dump:$O/pva2.txt,@after:4100:pathvars.set:NOPE=$NDM,@after:4800:pathvars.dump:$O/pva3.txt,@after:5000:tabs.dump:$O/pva3-tabs.txt,@after:5200:project.save,@after:5700:pathvars.close,@after:5900:pathvars.dump:$O/pva4.txt,@after:6200:$EXIT,@after:6800:$SKIP" 30
cp "$P/a.nsql-project" "$V1_OUT/pva.nsql-project" 2>/dev/null
expect "a-opened-by-itself" "$V1_OUT/pva0.txt" "open=true"
expect "a-asked-names" "$V1_OUT/pva0.txt" "asked=GONE, NOPE"
expect_path "a-row-ok" "$V1_OUT/pva0.txt" "row DATA|$DDM|OK · used by 1|ok=true"
expect_path "a-row-no-folder" "$V1_OUT/pva0.txt" "row GONE|$WKM/absent-gone|Folder not found on this PC · used by 2|ok=false"
expect_path "a-row-unused" "$V1_OUT/pva0.txt" "row IDLE|$WKM/absent-idle|Folder not found on this PC · used by 0|ok=false"
expect "a-row-undefined" "$V1_OUT/pva0.txt" "row NOPE||Not defined · used by 1|ok=false"
expect_re "a-before-placeholder-b" "$V1_OUT/pva0-tabs.txt" '^\*?b\.sql\|.*view=true'
expect_path "a-bad-folder-note" "$V1_OUT/pva1.txt" "note=Not a folder on this PC: $WKM/no-such-folder"
expect_path "a-bad-folder-not-applied" "$V1_OUT/pva1.txt" "row GONE|$WKM/absent-gone|Folder not found"
expect "a-bar-note" "$V1_OUT/pva1b.txt" "note=A folder path containing '|' cannot be stored."
expect_path "a-set-gone" "$V1_OUT/pva2.txt" "row GONE|$GDM|OK - set for this PC · used by 2|ok=true"
expect_re "a-set-gone-note-clear" "$V1_OUT/pva2.txt" '^note=$'
expect_path "a-set-nope" "$V1_OUT/pva3.txt" "row NOPE|$NDM|OK - set for this PC · used by 1|ok=true"
for f in a b c d; do expect_re "a-tab-$f-real" "$V1_OUT/pva3-tabs.txt" "^\\*?$f\\.sql\\|.*view=false"; done
expect "a-pc-paths-gone" "$V1_HOME/settings.conf" "var:GONE"
expect "a-pc-paths-nope" "$V1_HOME/settings.conf" "var:NOPE"
expect_path "a-file-keeps-shared-def" "$V1_OUT/pva.nsql-project" "\"GONE\": \"$WKM/absent-gone\""
expect "a-file-keeps-anchor" "$V1_OUT/pva.nsql-project" '"${var:GONE}/b.sql"'
expect "a-file-keeps-undefined-anchor" "$V1_OUT/pva.nsql-project" '"${var:NOPE}/sub/d.sql"'
expect_not_path "a-file-no-pc-path" "$V1_OUT/pva.nsql-project" "$GDM"
expect "a-closed" "$V1_OUT/pva4.txt" "open=false"

# ── b. 다시 열기 = 물을 것 없음 ───────────────────────────────────────────────────
rm -f "$V1_OUT"/pvb*.txt
HOME="$IHM" USERPROFILE="$IHM" v1_gui pvb "project.load:$PM/a.nsql-project,@after:1800:pathvars.dump:$O/pvb0.txt,@after:2000:tabs.dump:$O/pvb0-tabs.txt,@after:2300:$EXIT,@after:2900:$SKIP" 25
expect "b-not-opened" "$V1_OUT/pvb0.txt" "open=false"
expect_path "b-row-still-ok" "$V1_OUT/pvb0.txt" "row GONE|$GDM|OK - set for this PC · used by 2|ok=true"
expect_re "b-tab-b-real" "$V1_OUT/pvb0-tabs.txt" '^\*?b\.sql\|.*view=false'

# ── c. 설정 끔 = 저절로 안 열림 · 명령으로는 열림 ─────────────────────────────────────
ask off; mk c.nsql-project
rm -f "$V1_OUT"/pvc*.txt
HOME="$IHM" USERPROFILE="$IHM" v1_gui pvc "project.load:$PM/c.nsql-project,@after:1800:pathvars.dump:$O/pvc0.txt,@after:2000:log.dump:$O/pvc0-log.txt,@after:2200:project.path_vars,@after:2800:pathvars.dump:$O/pvc1.txt,@after:3100:$EXIT,@after:3700:$SKIP" 25
expect "c-off-not-opened" "$V1_OUT/pvc0.txt" "open=false"
expect_path "c-off-rows-still-listed" "$V1_OUT/pvc0.txt" "row GONE|$WKM/absent-gone|Folder not found on this PC · used by 2|ok=false"
expect "c-log-line-kept" "$V1_OUT/pvc0-log.txt" "path variables without a folder on this PC"
expect "c-command-opens" "$V1_OUT/pvc1.txt" "open=true"
expect_re "c-command-no-asked" "$V1_OUT/pvc1.txt" '^asked=$'

# ── d. 프로젝트 없이 ───────────────────────────────────────────────────────────
rm -f "$V1_OUT"/pvd*.txt
HOME="$IHM" USERPROFILE="$IHM" v1_gui pvd "@after:1200:project.path_vars,@after:1800:pathvars.dump:$O/pvd0.txt,@after:2100:$EXIT" 20
expect "d-opens-without-project" "$V1_OUT/pvd0.txt" "open=true"
expect_not "d-no-rows" "$V1_OUT/pvd0.txt" "row "

# ── e. 프로젝트 파일의 정의 넣기 · 지우기 ───────────────────────────────────────────
ask off; mk e.nsql-project
rm -f "$V1_OUT"/pve*.txt
HOME="$IHM" USERPROFILE="$IHM" v1_gui pve "project.load:$PM/e.nsql-project,@after:1800:project.path_vars,@after:2300:pathvars.define:NOPE=$NDM,@after:3000:pathvars.dump:$O/pve1.txt,@after:3200:tabs.dump:$O/pve1-tabs.txt,@after:3400:pathvars.define:DATA=$GDM,@after:3700:pathvars.dump:$O/pve2.txt,@after:3900:pathvars.define:bad name=$GDM,@after:4200:pathvars.dump:$O/pve3.txt,@after:4400:pathvars.define:SPARE=\${userHome}/spare,@after:4700:pathvars.dump:$O/pve4.txt,@after:4900:pathvars.remove:DATA,@after:5200:pathvars.dump:$O/pve5.txt,@after:5400:pathvars.remove:SPARE,@after:5700:pathvars.dump:$O/pve6.txt,@after:5900:project.save,@after:6500:$EXIT,@after:7100:$SKIP" 30
cp "$P/e.nsql-project" "$V1_OUT/pve.nsql-project" 2>/dev/null
expect_path "e-defined-row" "$V1_OUT/pve1.txt" "row NOPE|$NDM|OK · used by 1|ok=true|def=$NDM"
expect_re "e-defined-tab-real" "$V1_OUT/pve1-tabs.txt" '^\*?d\.sql\|.*view=false'
expect "e-in-use-note" "$V1_OUT/pve2.txt" "note=DATA is in use by open tabs or folders"
expect_path "e-in-use-def-kept" "$V1_OUT/pve2.txt" "row DATA|$DDM|OK · used by 1|ok=true|def=$DDM"
expect "e-bad-name-note" "$V1_OUT/pve3.txt" "note=Variable names may use letters"
expect_not "e-bad-name-not-added" "$V1_OUT/pve3.txt" "row bad name"
expect "e-spare-defined" "$V1_OUT/pve4.txt" 'used by 0|ok=false|def=${userHome}/spare'
expect "e-remove-in-use-note" "$V1_OUT/pve5.txt" "note=DATA is in use by open tabs or folders"
expect "e-remove-in-use-kept" "$V1_OUT/pve5.txt" "row DATA|"
expect_not "e-spare-removed" "$V1_OUT/pve6.txt" "row SPARE|"
expect_path "e-file-has-new-def" "$V1_OUT/pve.nsql-project" "\"NOPE\": \"$NDM\""
expect "e-file-keeps-anchor" "$V1_OUT/pve.nsql-project" '"${var:NOPE}/sub/d.sql"'
expect_not "e-file-no-spare" "$V1_OUT/pve.nsql-project" "SPARE"
expect_path "e-file-keeps-data-def" "$V1_OUT/pve.nsql-project" "\"DATA\": \"$DDM\""

rm -rf "$WK"
v1_done
