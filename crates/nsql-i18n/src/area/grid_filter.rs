//! 그리드 필터 문구(T-285 · 부분 결과에 필터를 걸 때 서버에서 다시 조회할지 묻는 카드 · `grid.filter_server = ask`).

crate::area_msgs! {
    /// 부분 결과 + 필터 = 묻기 카드(제목 · 본문 · 두 버튼).
    GridFilterMsg: 9 {
        AskTitle => ["Result is partially fetched", "결과를 일부만 가져왔습니다"],
        AskBody => [
            "The filter applies to the fetched rows only. Query the server again with this filter?",
            "필터는 가져온 행에만 적용됩니다. 이 필터로 서버에서 다시 조회할까요?"
        ],
        BtnServer => ["Query server", "서버에서 조회"],
        BtnLocal => ["Fetched rows only", "가져온 행만"],
    }
}
