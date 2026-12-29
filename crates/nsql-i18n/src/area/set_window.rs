//! 설정 범주 "Window"의 새 문구(영역 18 · T-590 주 창 최소 크기).

crate::area_msgs! {
    /// 창 설정 문구.
    SetWindowMsg: 18 {
        LblWindowMinWidth => ["Main window minimum width (px)", "주 창 최소 폭(px)"],
        DescWindowMinWidth => [
            "The main window cannot be made narrower than this · below the default the status bar drops its leftmost items to make room · applies from the next start",
            "주 창을 이보다 좁게 줄일 수 없다 · 기본값보다 낮추면 상태줄이 자리를 내려고 왼쪽 칸부터 뺀다 · 다음 실행부터 적용"
        ],
        LblWindowMinHeight => ["Main window minimum height (px)", "주 창 최소 높이(px)"],
        DescWindowMinHeight => [
            "The main window cannot be made shorter than this · applies from the next start",
            "주 창을 이보다 낮게 줄일 수 없다 · 다음 실행부터 적용"
        ],
    }
}
