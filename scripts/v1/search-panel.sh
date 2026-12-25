#!/usr/bin/env bash
# V1 search-panel — 파일 검색 패널 · 프로젝트 탐색기 필터의 결과가 맞는가(T-574 · docs/135 · 12-18). 헤드리스 · 격리 홈 · 입력 주입 0 · 임시 폴더만.
#   p1 파일 3,000개(일치 2,900개 · 4,350건)  → 파일 수 · 일치 수가 정확하고 같은 파일이 두 번 나오지 않는다(여러 틱에 나눠 합쳐도)
#   p2 일치 0                                → 파일 줄 0
#   p3 1 MB 한 줄 파일(일치 40건)            → 40건 전부
#   p4 CRLF 파일 + 줄 끝까지 닿는 정규식(`cd.*`) → 앱이 죽지 않고 1건(정규식 스위치 = AI 도구 길 · 결과 합치기는 같은 `SearchPanel::poll`)
#   p5 **화면에 없는 검색**(AI 도구 · 패널 안 엶 · 캐럿 깜빡임 끔 = 깨우는 사건 없음) → 전체 건수로 답한다(12-18 회귀: 일부만 받고 멈춰 답이 없었음)
#   p6 결과 상한(D-598 · search.max_matches=500)  → 정확히 500건에서 멈추고 "더 있음" · [모두 바꾸기]를 막고 파일을 건드리지 않는다
#   f1 한 폴더 3,000개에서 필터(`order` 1,500 · `order_0000` 5 · 없는 글 0) → hits가 정확하다
#   f2 **열거 중 필터**(하위 폴더 하나에 8,000개 · 열자마자 · 일치 4,000) → 여러 번에 나눠 들어와도 열거가 끝난 뒤 hits가 전체와 같다
#   필터 판정 = `NSQL_TRACE_SEARCH=1`의 `[search] filter … hits=` 줄(글 하나에 줄이 여러 개로 나뉘어도 마지막 줄).
. "$(dirname "$0")/../lib/v1.sh"
export NSQL_TRACE_SEARCH=1
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1sp-XXXX"); W=$(v1_m "$WK"); O=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/sp-*
mkdir -p "$WK/many" "$WK/line" "$WK/crlf" "$WK/wide/flat"
# 파일 만들기(awk 하나 = 3-OS 공용 · 경로는 $W = Windows의 `\`를 awk -v가 이스케이프로 풀지 않게): 짝수 번호 = order_ · 홀수 = stock_ · 앞 2,900개에 일치(짝수 1건 · 홀수 2건).
awk -v d="$W/many" 'BEGIN { for (i = 0; i < 3000; i++) { f = sprintf("%s/%s_%05d.sql", d, i % 2 ? "stock" : "order", i)
  if (i < 2900) printf "SELECT 1;\n-- needle %d\n%s", i, (i % 2 ? "-- needle again\n" : "") > f; else printf "SELECT 1;\n" > f
  close(f) } }'
awk -v f="$W/line/one.json" 'BEGIN { s = sprintf("%25000s", ""); gsub(/ /, "x", s); for (i = 0; i < 40; i++) printf "needle%s", s > f }'
printf 'ab cd ef\r\n' > "$WK/crlf/a.txt"
printf '{"version": 1, "folders": [{"path": "."}]}\n' > "$WK/many/p.nsql-project"
cp "$WK/many/p.nsql-project" "$WK/wide/"
awk -v d="$W/wide/flat" 'BEGIN { for (i = 0; i < 8000; i++) { f = sprintf("%s/%s_%05d.sql", d, i % 2 ? "stock" : "order", i); for (k = 0; k < 10; k++) print "-- needle " k > f; close(f) } }'
files() { grep -c "$(printf '\t')" "$1" 2>/dev/null; }                                   # 덤프의 파일 줄 수(이름 <탭> 건수)
hits() { awk -F'\t' 'NF == 2 { n += $2 } END { print n + 0 }' "$1" 2>/dev/null; }        # 일치 합
last_hits() { sed -n 's/.*\[search\] filter .* hits=\([0-9]*\).*/\1/p' "$1" | tail -1; }  # 마지막 필터 줄의 hits

v1_home en
v1_gui sp-panel "@after:1000:view.search,@after:1500:search.run:needle|$W/many,@after:6500:search.dump:$O/sp-1.txt,@after:7000:search.run:no_such_word|$W/many,@after:9500:search.dump:$O/sp-2.txt,\
@after:10000:search.run:needle|$W/line,@after:12500:search.dump:$O/sp-3.txt,@after:13000:file.exit" 30
expect_eq "p1-file-count" "$(files "$V1_OUT/sp-1.txt")" 2900
expect_eq "p1-match-count" "$(hits "$V1_OUT/sp-1.txt")" 4350
expect_eq "p1-no-duplicate-file" "$(cut -f1 "$V1_OUT/sp-1.txt" | grep '\.sql$' | sort | uniq -d | wc -l | tr -d ' ')" 0
expect "p1-finished" "$V1_OUT/sp-1.txt" "4350 matches"
expect "p2-no-results" "$V1_OUT/sp-2.txt" "No results"
expect_eq "p2-file-count" "$(files "$V1_OUT/sp-2.txt")" 0
expect_eq "p3-long-line-matches" "$(hits "$V1_OUT/sp-3.txt")" 40
expect_not "p-no-panic" "$V1_OUT/sp-panel.stderr" "panicked"

v1_gui sp-crlf "@after:1000:ai.tool:search_files|query=cd.*;regex=true;where=$W/crlf|$O/sp-4.txt,@after:4000:file.exit" 15
expect "p4-crlf-regex-ok" "$V1_OUT/sp-4.txt" "ok=true"
expect "p4-crlf-regex-one-match" "$V1_OUT/sp-4.txt" "1 match(es) in 1 file(s)"
expect "p4-crlf-regex-line" "$V1_OUT/sp-4.txt" "a.txt:1:4"
expect_not "p4-no-panic" "$V1_OUT/sp-crlf.stderr" "panicked"

v1_home en; v1_set "editor.caret_blink=off"
v1_gui sp-hidden "@after:1500:ai.tool:search_files|query=needle;where=$W/wide|$O/sp-5.txt,@after:9000:file.exit" 20
expect "p5-hidden-search-answers-all" "$V1_OUT/sp-5.txt" "80000 match(es) in 8000 file(s)"

v1_home en; v1_set "search.max_matches=500"
sum_before=$(cat "$WK"/many/*.sql | cksum)
v1_gui sp-cap "@after:1000:view.search,@after:1500:search.run:needle|$W/many,@after:5000:search.dump:$O/sp-6.txt,@after:5500:search.replace_all:CHANGED,@after:6500:status.dump:$O/sp-6s.txt,@after:7000:file.exit" 20
expect_eq "p6-stops-at-limit" "$(hits "$V1_OUT/sp-6.txt")" 500
expect "p6-says-more-exist" "$V1_OUT/sp-6.txt" "stopped at 500 matches, more exist"
expect "p6-replace-all-blocked" "$V1_OUT/sp-6s.txt" "Replace All was not run"
expect_eq "p6-files-untouched" "$(cat "$WK"/many/*.sql | cksum)" "$sum_before"

# 필터마다 앱을 따로 띄운다(stderr의 마지막 hits = 그 글의 결과) — <꼬리표> <글> <필터를 넣는 시각 ms> <기대 hits> [트리 · 기본 many]
filter_case() {
  v1_home en; v1_set "project.autosave=off"
  v1_gui "sp-$1" "project.panel:on,@after:$3:project.filter:$2,@after:$(($3 + 4000)):file.exit,@after:$(($3 + 4500)):toolbar.pick:project.exit_skip" 20 "$W/${5:-many}/p.nsql-project"
  expect_eq "$1-hits" "$(last_hits "$V1_OUT/sp-$1.stderr")" "$4"
  expect_not "$1-no-panic" "$V1_OUT/sp-$1.stderr" "panicked"
}
filter_case f1-common order 3000 1500
filter_case f1-narrow order_0000 3000 5
filter_case f1-none no_such_file 3000 0
filter_case f2-early order 1 4000 wide
# 정말 열거 중이었나 = 0보다 크고 전체보다 작은 hits 줄이 있다. 한 번에 다 들어온 빠른 PC면 판정 불가(SKIP · 실패 아님).
mid=$(sed -n 's/.*\[search\] filter .* hits=\([0-9]*\).*/\1/p' "$V1_OUT/sp-f2-early.stderr" | awk '$1 > 0 && $1 < 4000' | wc -l | tr -d ' ')
if [ "$mid" -gt 0 ]; then v1_pass "f2-early-was-partial"; else echo "SKIP $V1_NAME f2-early-was-partial 열거가 한 번에 끝남"; fi
rm -rf "$WK"
v1_done
