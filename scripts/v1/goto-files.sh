#!/usr/bin/env bash
# V1 goto-files — Go to Anything 파일 목록(T-559 · 준비한 프로젝트 파일 목록을 열기 사이에 다시 쓴다). 헤드리스 · 격리 홈 · 입력 주입 0.
#   a 열린 탭과 겹치는 프로젝트 파일은 한 번만(탭 항목만) · 프로젝트 파일은 상대 경로 라벨
#   b 고른 항목 = 그 파일이 열린다(번호 ↔ 파일 대응)
#   c 디스크에서 파일이 생기고 지워진 뒤(폴더 감시) 다시 열면 = 새 파일이 보이고 지운 파일은 없다 · 고르면 **새 번호 기준으로** 맞는 파일
#   d 설정 `project.goto_cache_secs=0`(재사용 끔)에서도 같은 결과
#   임시 폴더 = OS 임시 `nsql-v1gf-*`(끝나면 삭제).
. "$(dirname "$0")/../lib/v1.sh"
run() { # $1 꼬리표 · $2.. 추가 설정 줄
  local t=$1; shift
  v1_home en
  v1_set "project.autosave=off" "$@"
  local WK; WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1gf-XXXX")
  local P="$WK/proj"; mkdir -p "$P/sub"
  printf 'SELECT 1;\n' > "$P/a_one.sql"; printf 'SELECT 2;\n' > "$P/b_two.sql"; printf 'SELECT 3;\n' > "$P/sub/c_three.sql"
  printf '{"version": 1, "folders": [{"path": "."}]}\n' > "$P/p.nsql-project"
  local O; O=$(v1_m "$V1_OUT")
  # 4초 뒤 디스크 변경(앱 밖 · 폴더 감시가 잡는다): 새 파일 + 삭제.
  ( sleep 5; printf 'SELECT 4;\n' > "$P/d_new.sql"; rm -f "$P/b_two.sql" ) &
  local bg=$!
  v1_gui "gf-$t" "@after:2000:view.goto_anything,@after:2400:palette.dump:$O/gf-$t-a.txt,@after:2600:palette.query:c_three,@after:2900:palette.pick:0,@after:3300:tabs.dump:$O/gf-$t-b.txt,\
@after:8000:view.goto_anything,@after:8300:palette.query:d_new,@after:8600:palette.dump:$O/gf-$t-c1.txt,@after:8800:palette.query:b_two,@after:9100:palette.dump:$O/gf-$t-c2.txt,\
@after:9300:palette.query:d_new,@after:9600:palette.pick:0,@after:10000:tabs.dump:$O/gf-$t-c3.txt,\
@after:10300:view.goto_anything,@after:10600:palette.query:a_one,@after:10900:palette.dump:$O/gf-$t-c4.txt,@after:11200:file.exit,@after:11700:toolbar.pick:project.exit_skip" 30 "$(v1_m "$P/p.nsql-project")" "$(v1_m "$P/a_one.sql")"
  wait $bg 2>/dev/null
  rm -rf "$WK"
  # a: 열린 탭 a_one.sql은 탭 항목 하나뿐 · 프로젝트 파일은 상대 경로
  expect "$t-a-tab-entry" "$V1_OUT/gf-$t-a.txt" "a_one.sql  -  "
  expect_not "$t-a-no-duplicate" "$V1_OUT/gf-$t-a.txt" "a_one.sql  -  a_one.sql"
  expect "$t-a-relative-label" "$V1_OUT/gf-$t-a.txt" "c_three.sql  -  sub/c_three.sql"
  expect "$t-a-plain-label" "$V1_OUT/gf-$t-a.txt" "b_two.sql  -  b_two.sql"
  # b: 고른 것이 열렸다
  expect "$t-b-picked-opens" "$V1_OUT/gf-$t-b.txt" "*c_three.sql"
  # c: 디스크 변경 뒤
  expect "$t-c1-new-file-listed" "$V1_OUT/gf-$t-c1.txt" "d_new.sql  -  d_new.sql"
  expect_not "$t-c2-deleted-file-gone" "$V1_OUT/gf-$t-c2.txt" "b_two.sql  -  b_two.sql"
  expect "$t-c3-pick-after-change" "$V1_OUT/gf-$t-c3.txt" "*d_new.sql"
  expect_not "$t-c4-still-no-duplicate" "$V1_OUT/gf-$t-c4.txt" "a_one.sql  -  a_one.sql"
  expect_not "$t-no-panic" "$V1_OUT/gf-$t.stderr" "panicked"
}
run on
run off "project.goto_cache_secs=0"
v1_done
