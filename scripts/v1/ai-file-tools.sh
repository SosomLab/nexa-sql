#!/usr/bin/env bash
# V1 ai-file-tools — AI 파일 도구(read_file · write_file · edit_file): 탭 · 포커스를 건드리지 않는 백그라운드 파일 I/O(사용자 12-06).
#   헤드리스 · 격리 홈 · 접속 없음 · 입력 주입 0 · 임시 폴더만. 도구는 기동 명령 `ai.tool:<이름>|<k=v;k=v>|<파일>`로 직접 돌린다.
#   기준 폴더 = 파일 모드라 연 파일(a.sql)이 있는 폴더.
#   A 설정 끔(기본):
#     s1 write_file notes/rec.md   → ok=true · 파일 생김 · 탭 목록에 rec.md 없음 · 활성 탭 = a.sql 그대로
#     s2 edit_file hello → bye     → 디스크 글 바뀜
#     s3 read_file                 → 바뀐 글이 나온다
#     s4 write_file ../out.md      → ok=false(기준 폴더 밖) · 파일 안 생김
#     s5 open_file notes/rec.md    → ok=false(SQL이 아닌 파일은 탭으로 열지 않는다)
#     s6 run_command file.save_as  → ok=false(탭으로 파일을 만들지 않는다)
#     s7 open_file b.sql           → ok=true(SQL 파일은 탭으로 연다)
#   B 설정 켬(ai.edit_in_tabs=on):
#     t1 write_file                → ok=false(탭에서 고치라는 안내) · 파일 안 생김
#     t2 open_file notes.md        → ok=true
#   C `.git` 안은 어떤 꼴로도 못 쓴다(12-26 · Windows는 이름 끝의 점 · 공백을 떼어 `.git.`도 같은 폴더 → 우회였음):
#     g1 write_file .git/hooks/p0  g2 .git./hooks/p1  g3 `.git /hooks/p2` → ok=false · 파일 안 생김 · g4 .gitignore → ok=true(비슷한 이름은 허용)
. "$(dirname "$0")/../lib/v1.sh"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1af-XXXX"); W=$(v1_m "$WK"); O=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/af-*.txt
mkdir -p "$WK/in"
printf 'SELECT 1 FROM dual;\n' > "$WK/in/a.sql"
printf 'SELECT 2 FROM dual;\n' > "$WK/in/b.sql"
printf 'plain note\n' > "$WK/in/notes.md"
v1_home en
v1_gui af "open:$W/in/a.sql,@after:1500:ai.tool:write_file|path=notes/rec.md;text=hello world|$O/af-1.txt,@after:2500:ai.tool:list_tabs||$O/af-1t.txt,@after:3500:ai.tool:edit_file|path=notes/rec.md;old_text=hello;new_text=bye|$O/af-2.txt,@after:4500:ai.tool:read_file|path=notes/rec.md|$O/af-3.txt,@after:5500:ai.tool:write_file|path=../out.md;text=x|$O/af-4.txt,@after:6500:ai.tool:open_file|path=notes/rec.md|$O/af-5.txt,@after:7500:ai.tool:run_command|id=file.save_as|$O/af-6.txt,@after:8500:ai.tool:list_tabs||$O/af-6t.txt,@after:9500:ai.tool:open_file|path=b.sql|$O/af-7.txt,@after:11000:file.exit" 25
expect "s1-write-ok" "$V1_OUT/af-1.txt" "ok=true"
expect "s1-says-created" "$V1_OUT/af-1.txt" "created notes/rec.md"
expect_not "s1-no-tab-for-file" "$V1_OUT/af-1t.txt" "rec.md"
expect "s1-active-tab-kept" "$V1_OUT/af-1t.txt" "a.sql"
expect "s2-edit-ok" "$V1_OUT/af-2.txt" "ok=true"
expect "s2-disk-changed" "$WK/in/notes/rec.md" "bye world"
expect "s3-read-ok" "$V1_OUT/af-3.txt" "ok=true"
expect "s3-read-text" "$V1_OUT/af-3.txt" "bye world"
expect "s4-outside-rejected" "$V1_OUT/af-4.txt" "ok=false"
expect "s4-says-outside" "$V1_OUT/af-4.txt" "outside the base folder"
if [ ! -e "$WK/out.md" ]; then v1_pass "s4-nothing-written-outside"; else v1_failmsg "s4-nothing-written-outside" "파일이 생겼다"; fi
expect "s5-md-not-opened-in-tab" "$V1_OUT/af-5.txt" "ok=false"
expect "s5-points-to-file-tools" "$V1_OUT/af-5.txt" "read_file"
expect "s6-save-as-blocked" "$V1_OUT/af-6.txt" "ok=false"
expect_not "s6-still-no-tab-for-file" "$V1_OUT/af-6t.txt" "rec.md"
expect "s7-sql-opens-in-tab" "$V1_OUT/af-7.txt" "ok=true"
expect_not "no-panic-off" "$V1_OUT/af.stderr" "panicked"
# A2 승인 카드 미리보기 · 미저장 탭 보호(설정 끔):
#     p1 edit_file 미리보기      → 지우는 줄(plain note) · 더하는 줄(changed note)이 보인다 · 디스크는 그대로
#     p2 write_file 새 파일 미리보기 → 더하는 줄이 보인다 · 파일은 안 생김
#     d1 b.sql을 탭에서 고친 채(미저장) edit_file → ok=false(unsaved changes) · 디스크 그대로
printf -- '-- typed by the user\n' > "$WK/paste.txt"
v1_home en
v1_gui afp "open:$W/in/a.sql,@after:1500:ai.preview:edit_file|path=notes.md;old_text=plain;new_text=changed|$O/af-p1.txt,@after:2200:ai.preview:write_file|path=notes/new.md;text=brand new line|$O/af-p2.txt,@after:3000:open:$W/in/b.sql,@after:4000:editor.paste:$W/paste.txt,@after:4800:ai.tool:edit_file|path=b.sql;old_text=SELECT 2;new_text=SELECT 3|$O/af-d1.txt,@after:6000:file.exit,@after:6500:toolbar.pick:project.exit_skip" 20
expect "p1-preview-removed-line" "$V1_OUT/af-p1.txt" "plain note"
expect "p1-preview-added-line" "$V1_OUT/af-p1.txt" "changed note"
expect "p1-disk-untouched" "$WK/in/notes.md" "plain note"
expect "p2-preview-new-file" "$V1_OUT/af-p2.txt" "brand new line"
if [ ! -e "$WK/in/notes/new.md" ]; then v1_pass "p2-nothing-written"; else v1_failmsg "p2-nothing-written" "파일이 생겼다"; fi
expect "d1-dirty-tab-refused" "$V1_OUT/af-d1.txt" "ok=false"
expect "d1-says-unsaved" "$V1_OUT/af-d1.txt" "unsaved changes"
expect "d1-disk-untouched" "$WK/in/b.sql" "SELECT 2"
expect_not "no-panic-preview" "$V1_OUT/afp.stderr" "panicked"
v1_home en
v1_set "ai.edit_in_tabs=on"
v1_gui afon "open:$W/in/a.sql,@after:1500:ai.tool:write_file|path=notes/on.md;text=x|$O/af-t1.txt,@after:2500:ai.tool:open_file|path=notes.md|$O/af-t2.txt,@after:4000:file.exit" 15
expect "t1-write-rejected-when-on" "$V1_OUT/af-t1.txt" "ok=false"
expect "t1-points-to-tab-editing" "$V1_OUT/af-t1.txt" "open_file"
if [ ! -e "$WK/in/notes/on.md" ]; then v1_pass "t1-nothing-written"; else v1_failmsg "t1-nothing-written" "파일이 생겼다"; fi
expect "t2-md-opens-in-tab-when-on" "$V1_OUT/af-t2.txt" "ok=true"
expect_not "no-panic-on" "$V1_OUT/afon.stderr" "panicked"
mkdir -p "$WK/in/.git/hooks"
v1_home en
v1_gui afg "open:$W/in/a.sql,@after:1500:ai.tool:write_file|path=.git/hooks/p0;text=x|$O/af-g1.txt,@after:2300:ai.tool:write_file|path=.git./hooks/p1;text=x|$O/af-g2.txt,@after:3100:ai.tool:write_file|path=.git /hooks/p2;text=x|$O/af-g3.txt,@after:3900:ai.tool:write_file|path=.gitignore;text=target|$O/af-g4.txt,@after:5000:file.exit" 15
for k in 1 2 3; do expect "g$k-git-write-rejected" "$V1_OUT/af-g$k.txt" "ok=false"; done
expect_eq "g-nothing-written-in-git" "$(ls -A "$WK/in/.git/hooks" | tr '\n' ' ')" ""
expect "g4-gitignore-allowed" "$V1_OUT/af-g4.txt" "ok=true"
expect_not "no-panic-git" "$V1_OUT/afg.stderr" "panicked"
rm -rf "$WK"
v1_done
