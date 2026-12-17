//! 파일 검색 결과 상한 문구(D-598 · docs/135 §6 · 사용자 12-18).

crate::area_msgs! {
    /// 결과 상한 — 설정 · 상태줄 · [모두 바꾸기] 막음.
    SearchCapMsg: 13 {
        LblMax => ["Maximum matches", "최대 일치 수"],
        DescMax => [
            "Stop a file search after this many matches, so that searching a large folder for a common word does not use more and more memory. Replace All is not available for a search that stopped early. 0 = no limit",
            "파일 검색이 이만큼 찾으면 멈춥니다. 큰 폴더에서 흔한 글자를 찾을 때 메모리가 끝없이 느는 것을 막습니다. 중간에 멈춘 검색에는 [모두 바꾸기]를 쓸 수 없습니다. 0 = 제한 없음"
        ],
        StCapped => [
            "{0} files · stopped at {1} matches, more exist (search.max_matches) · {2}s",
            "{0} 파일 · {1} 일치에서 멈춤, 더 있음(search.max_matches) · {2}s"
        ],
        ReplaceBlocked => [
            "Replace All was not run: the search stopped at its limit, so some files are not in the list. Narrow the search or raise search.max_matches",
            "[모두 바꾸기]를 실행하지 않았습니다: 검색이 상한에서 멈춰 목록에 없는 파일이 있습니다. 검색 범위를 좁히거나 search.max_matches를 올리세요"
        ],
    }
}
