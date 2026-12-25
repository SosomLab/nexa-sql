#!/usr/bin/env bash
# V1 cli-project-vars — CLI `nsql project vars`(T-172 ③ · D-583 ① · docs/73 §4-2): 격리 홈 · 헤드리스 · 출력 · 파일 문자열 대조.
#   a. 목록: 정의(있는 폴더 = ok · 없는 폴더 = missing) · 정의 없는 이름(undefined) · 쓰임 수
#   b. `set 이름=폴더`(이 PC): 없는 폴더 · `|` 든 경로 · 이름 꼴 = 거절(종료 1 · 파일 · 설정 그대로) · 있는 폴더 = 설정 `project.pc_paths`에
#      `var:이름` + 고유 번호가 없던 파일에 `"id"` 적힘 + 목록이 ok로 · 파일의 정의 · 탭 글은 그대로
#   c. GUI가 그 값을 읽는다: 같은 홈으로 프로젝트를 열면 자리 탭 없이 진짜 탭(물을 것이 없어 경로 변수 창도 안 열린다)
#   d. `set --shared` = 파일 `vars`에 적힘 · version 3 · 다른 키 보존 / `unset --shared` = 정의만 빠지고 앵커 경로는 남음(안내 줄)
#   e. `unset`(이 PC) = 대응표에서 빠짐 · 없는 것을 지우면 종료 1
#   f. 프로젝트 파일이 아닌 것 · 없는 파일 = 종료 1 · 인자 없음 = 사용법(종료 2)
#   임시 폴더 = OS 임시 `nsql-v1cv-*`(끝나면 삭제).
. "$(dirname "$0")/../lib/v1.sh"
expect_re() { if grep -qE -- "$3" "$2" 2>/dev/null; then v1_pass "$1"; else v1_failmsg "$1" "/$3/ 없음 · $(head -c 300 "$2" 2>/dev/null | tr '\n' ' ')"; fi; }
v1_home en
v1_set "project.autosave=off"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1cv-XXXX")
P="$WK/proj"; DD="$WK/data"; GD="$WK/gd"; ND="$WK/nd"; IH="$WK/home"
mkdir -p "$P" "$DD" "$GD" "$ND/sub" "$IH"
printf 'SELECT 1 AS a FROM dual;\n' > "$DD/a.sql"; printf 'SELECT 2 AS b FROM dual;\n' > "$GD/b.sql"; printf 'SELECT 4 AS d FROM dual;\n' > "$ND/sub/d.sql"
PM=$(v1_m "$P"); DDM=$(v1_m "$DD"); GDM=$(v1_m "$GD"); NDM=$(v1_m "$ND"); IHM=$(v1_m "$IH"); O=$(v1_m "$V1_OUT"); WKM=$(v1_m "$WK")
F="$P/c.nsql-project"; FM="$PM/c.nsql-project"
printf '{"version": 3, "vars": {"DATA": "%s", "GONE": "%s/absent-gone"}, "folders": [{"path": "."}], "active": 0, "keepme": {"z": 1}, "tabs": [{"path": "${var:DATA}/a.sql", "title": "a.sql", "id": 71}, {"path": "${var:GONE}/b.sql", "title": "b.sql", "id": 72}, {"path": "${var:NOPE}/sub/d.sql", "title": "d.sql", "id": 73}]}\n' "$DDM" "$WKM" > "$F"
TAB=$(printf '\t')
run() { local tag=$1; shift; HOME="$IHM" USERPROFILE="$IHM" v1_cli project vars "$@" > "$V1_OUT/$tag.txt"; echo $? > "$V1_OUT/$tag.rc"; }
rc() { cat "$V1_OUT/$1.rc"; }
rm -f "$V1_OUT"/cv*.txt "$V1_OUT"/cv*.rc

# ── a. 목록 ─────────────────────────────────────────────────────────────────
run cva "$FM"
expect_eq "a-rc" "$(rc cva)" 0
expect_path "a-ok" "$V1_OUT/cva.txt" "DATA${TAB}ok${TAB}1${TAB}$DDM${TAB}$DDM"
expect_path "a-missing" "$V1_OUT/cva.txt" "GONE${TAB}missing${TAB}1${TAB}$WKM/absent-gone${TAB}$WKM/absent-gone"
expect "a-undefined" "$V1_OUT/cva.txt" "NOPE${TAB}undefined${TAB}1${TAB}${TAB}"

# ── b. 이 PC의 폴더 ──────────────────────────────────────────────────────────────
cp "$F" "$V1_OUT/cv-before.nsql-project"
run cvb1 "$FM" set "GONE=$WKM/no-such"; expect_eq "b-no-folder-rc" "$(rc cvb1)" 1; expect "b-no-folder-msg" "$V1_OUT/cvb1.txt" "Not a folder on this PC"
run cvb2 "$FM" set "GONE=$WKM/x|y"; expect_eq "b-bar-rc" "$(rc cvb2)" 1; expect "b-bar-msg" "$V1_OUT/cvb2.txt" "cannot be stored"
run cvb3 "$FM" set "bad name=$GDM"; expect_eq "b-name-rc" "$(rc cvb3)" 1; expect "b-name-msg" "$V1_OUT/cvb3.txt" "Variable names may use"
run cvb4 "$FM" set "GONE"; expect_eq "b-syntax-rc" "$(rc cvb4)" 1
expect_eq "b-rejects-leave-file" "$(cmp -s "$F" "$V1_OUT/cv-before.nsql-project" && echo same)" same
expect_not "b-rejects-leave-settings" "$V1_HOME/settings.conf" "var:"
run cvb5 "$FM" set "GONE=$GDM"; expect_eq "b-set-rc" "$(rc cvb5)" 0
expect_path "b-set-msg" "$V1_OUT/cvb5.txt" "GONE on this PC: $GDM"
expect "b-set-id-note" "$V1_OUT/cvb5.txt" "had no id"
expect "b-file-got-id" "$F" '"id"'
expect_path "b-settings-row" "$V1_HOME/settings.conf" "var:GONE|$GDM"
expect_path "b-file-def-kept" "$F" "$WKM/absent-gone"
expect "b-file-anchor-kept" "$F" '${var:GONE}/b.sql'
expect_not_path "b-file-no-pc-path" "$F" "$GDM"
expect "b-file-other-key-kept" "$F" "keepme"
run cvb6 "$FM" set "NOPE=$NDM"; expect_eq "b-set-undefined-rc" "$(rc cvb6)" 0
expect_not "b-second-set-no-id-note" "$V1_OUT/cvb6.txt" "had no id"
run cvb7 "$FM"
expect_path "b-list-gone-ok" "$V1_OUT/cvb7.txt" "GONE${TAB}ok${TAB}1${TAB}$GDM${TAB}$WKM/absent-gone"
expect_path "b-list-nope-ok" "$V1_OUT/cvb7.txt" "NOPE${TAB}ok${TAB}1${TAB}$NDM${TAB}"

# ── c. GUI가 읽는다 ────────────────────────────────────────────────────────────
v1_set "project.ask_path_vars=on"
rm -f "$V1_OUT"/cvc*.txt
HOME="$IHM" USERPROFILE="$IHM" v1_gui cvc "project.load:$FM,@after:1800:tabs.dump:$O/cvc-tabs.txt,@after:2000:pathvars.dump:$O/cvc-pv.txt,@after:2300:file.exit,@after:2900:toolbar.pick:project.exit_skip" 25
for f in a b d; do expect_re "c-gui-tab-$f-real" "$V1_OUT/cvc-tabs.txt" "^\\*?$f\\.sql\\|.*view=false"; done
expect "c-gui-nothing-to-ask" "$V1_OUT/cvc-pv.txt" "open=false"
expect_path "c-gui-row" "$V1_OUT/cvc-pv.txt" "row GONE|$GDM|OK - set for this PC · used by 1|ok=true"

# ── d. 파일의 정의 ─────────────────────────────────────────────────────────────
printf '{"version": 2, "folders": [{"path": "."}], "keepme": {"z": 1}, "tabs": [{"path": "${var:LIB}/q.sql", "title": "q.sql", "id": 81}]}\n' > "$P/d.nsql-project"
run cvd1 "$PM/d.nsql-project" set 'LIB=${userHome}/lib' --shared; expect_eq "d-shared-rc" "$(rc cvd1)" 0
expect "d-shared-msg" "$V1_OUT/cvd1.txt" 'LIB in the project file: ${userHome}/lib'
expect "d-file-def" "$P/d.nsql-project" '${userHome}/lib'
expect_re "d-file-version3" "$P/d.nsql-project" '"version": ?3'
expect "d-file-other-key" "$P/d.nsql-project" "keepme"
expect "d-file-tab-kept" "$P/d.nsql-project" '${var:LIB}/q.sql'
run cvd2 "$PM/d.nsql-project"
expect_path "d-list" "$V1_OUT/cvd2.txt" "LIB${TAB}missing${TAB}1${TAB}$IHM/lib${TAB}\${userHome}/lib"
run cvd3 "$PM/d.nsql-project" set 'LIB=${var:X}/y' --shared; expect_eq "d-ref-rc" "$(rc cvd3)" 1
run cvd4 "$PM/d.nsql-project" unset LIB --shared; expect_eq "d-unset-rc" "$(rc cvd4)" 0
expect "d-unset-note" "$V1_OUT/cvd4.txt" 'still use ${var:LIB}'
expect_not "d-unset-def-gone" "$P/d.nsql-project" '${userHome}/lib'
expect "d-unset-anchor-kept" "$P/d.nsql-project" '${var:LIB}/q.sql'
run cvd5 "$PM/d.nsql-project" unset LIB --shared; expect_eq "d-unset-again-rc" "$(rc cvd5)" 1

# ── e. 이 PC 값 지우기 ──────────────────────────────────────────────────────────
run cve1 "$FM" unset GONE; expect_eq "e-unset-rc" "$(rc cve1)" 0
expect_not "e-settings-row-gone" "$V1_HOME/settings.conf" "var:GONE"
expect "e-other-row-kept" "$V1_HOME/settings.conf" "var:NOPE"
run cve2 "$FM" unset GONE; expect_eq "e-unset-again-rc" "$(rc cve2)" 1
run cve3 "$FM"; expect "e-list-missing-again" "$V1_OUT/cve3.txt" "GONE${TAB}missing${TAB}1"

# ── f. 잘못된 대상 ─────────────────────────────────────────────────────────────
run cvf1 "$PM/none.nsql-project"; expect_eq "f-no-file-rc" "$(rc cvf1)" 1
printf 'x\n' > "$P/plain.txt"; run cvf2 "$PM/plain.txt"; expect_eq "f-not-project-rc" "$(rc cvf2)" 1
HOME="$IHM" USERPROFILE="$IHM" v1_cli project > "$V1_OUT/cvf3.txt"; expect_eq "f-usage-rc" "$?" 2
HOME="$IHM" USERPROFILE="$IHM" v1_cli help project > "$V1_OUT/cvf4.txt"; expect "f-help" "$V1_OUT/cvf4.txt" "nsql project vars"

rm -rf "$WK"
v1_done
