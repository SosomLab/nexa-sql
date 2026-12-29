//! 설정 범주 "인텔리센스"의 새 문구(T-264 · 권한을 확인하지 못한 객체의 완성 후보).

crate::area_msgs! {
    /// 인텔리센스 설정 문구.
    SetIntelMsg: 21 {
        LblUnverified => ["Objects this account has not verified", "이 계정으로 확인하지 못한 객체"],
        DescUnverified => [
            "When the catalog shown to this tab was read by another account (shared explorer pane, or a pane of another account on the same database), objects outside your current schema and PUBLIC may not be accessible to you. hide = leave them out of completion · dim = list them below the others, marked as unverified",
            "이 탭이 보는 카탈로그를 다른 계정이 읽었을 때(탐색기 칸 공유 · 같은 데이터베이스의 다른 계정 칸), 현재 스키마와 PUBLIC 밖의 객체는 이 계정으로 접근할 수 없을 수 있습니다. hide = 완성 후보에서 뺌 · dim = 다른 후보 아래에 미확인 표시와 함께 보임"
        ],
        ValUnverifiedHide => ["Hide", "숨김"],
        ValUnverifiedDim => ["Show, marked as unverified", "미확인 표시와 함께 보임"],
        MarkUnverified => ["unverified", "미확인"],
    }
}
