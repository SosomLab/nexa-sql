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
        // 다른 DB 객체의 삭제 · 구조 편집을 막는 안내(SQL Server · 사용자 12-30): {0} = 객체 · {1} = 그 객체의 DB.
        StOtherDb => [
            "{0} belongs to database {1}, not the session's current database - switch to {1} first (USE), then try again",
            "{0}은(는) {1} 데이터베이스의 객체입니다(세션의 현재 DB 가 아님) - {1}(으)로 전환한 뒤 다시 하세요"
        ],
        // 결과를 다시 질의하는 동작(이어 받기 · 건수 · 값 목록 · 내보내기)을 막는 안내(SQL Server · T-601 · 12-31): {0} = 결과를 만든 DB.
        StOtherDbResult => [
            "This result came from database {0}, not the session's current database - switch to {0} first (USE), then try again",
            "이 결과는 {0} 데이터베이스에서 조회한 것입니다(세션의 현재 DB 가 아님) - {0}(으)로 전환한 뒤 다시 하세요"
        ],
    }
}
