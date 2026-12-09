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
        // 값 목록 팝업의 아래 줄 — 부분 결과일 때 서버에서 값 읽기(T-284 · 103 §3-3).
        VpickReadServer => [
            "Fetched rows only - click to read values from the server",
            "가져온 행 기준 - 누르면 서버에서 값을 읽습니다"
        ],
        VpickLoading => ["Reading values from the server...", "서버에서 값을 읽는 중..."],
        VpickServer => ["Values read from the server", "서버에서 읽은 값"],
        VpickServerCapped => [
            "Values read from the server - first {0} only (more exist)",
            "서버에서 읽은 값 - 처음 {0}개만(더 있음)"
        ],
        CardValues => ["Filter values", "필터 값 읽기"],
        LblServerValuesMax => ["Values read from the server (max)", "서버에서 읽는 값 수(상한)"],
        DescServerValuesMax => [
            "When a result is only partially fetched, the value list of a column filter shows the fetched rows only; clicking the line below the list reads the distinct values from the server instead (one query on that tab's session). This is the most values read. The list says so when the limit is reached",
            "결과를 일부만 가져온 상태에서 열 필터의 값 목록은 가져온 행만 보여 줍니다. 목록 아래 줄을 누르면 서버에서 고유 값을 대신 읽습니다(그 탭의 세션으로 질의 한 번). 이 값은 읽는 최대 개수이고, 상한에 닿으면 목록에 그렇게 표시합니다"
        ],
    }
}
