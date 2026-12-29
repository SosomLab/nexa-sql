//! 객체 탐색기 검색창(필터 틀) 문구(T-209 · 12-29).

crate::area_msgs! {
    /// 필터 틀 오른쪽 토글의 툴팁.
    ExplorerFilterMsg: 17 {
        TipScopeShown => ["Search the shown server only", "보이는 서버만 검색"],
        StMenuTargetChanged => [
            "The selection changed while the menu was open - nothing was run",
            "메뉴가 열린 동안 대상이 바뀌어 실행하지 않았습니다"
        ],
        // 서버 헤더 덧말(T-209 구멍 4 · 5): 이름 인덱스를 읽지 못한 단위 수 · 일치가 상한에서 잘림.
        HdrIndexFailed => ["index failed {0}", "인덱스 실패 {0}"],
        HdrHitsCapped => ["matches capped", "일치 상한"],
    }
}
