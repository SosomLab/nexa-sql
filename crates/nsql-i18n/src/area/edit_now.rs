//! 편집기 "지금 넣기" 문구(T-331 · 사용자 12-10 "방언별 리터럴").

crate::area_msgs! {
    /// 지금 넣기 — 편집 메뉴의 하위 메뉴 머리 + 팔레트 · 메뉴 네 항목.
    EditNowMsg: 8 {
        MnInsertNow => ["Insert Now", "지금 넣기"],
        MnDate => ["Insert Now: Date Literal", "지금 넣기: 날짜 리터럴"],
        MnTime => ["Insert Now: Time Literal", "지금 넣기: 시간 리터럴"],
        MnDateTime => ["Insert Now: Date and Time Literal", "지금 넣기: 일시 리터럴"],
        MnTs => [
            "Insert Now: Timestamp Literal (fractional seconds)",
            "지금 넣기: 타임스탬프 리터럴(소수 초)"
        ],
    }
}
