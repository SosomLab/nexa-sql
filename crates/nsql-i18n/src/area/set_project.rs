//! 설정 범주 "Project"의 새 문구(영역 2 · T-559).

crate::area_msgs! {
    /// 프로젝트 설정 문구.
    SetProjectMsg: 2 {
        LblGotoCacheSecs => ["Go to Anything file list reuse (s)", "Go to Anything 파일 목록 재사용(초)"],
        DescGotoCacheSecs => [
            "Keep the prepared project file list (labels and search text) between openings of Go to Anything so reopening does not rebuild it · released after this many seconds without use · 0 = rebuild every time (uses less memory on very large projects)",
            "Go to Anything을 다시 열 때 프로젝트 파일 목록(라벨 · 검색용 글)을 새로 만들지 않고 다시 쓴다 · 이 시간(초) 동안 쓰지 않으면 놓는다 · 0 = 열 때마다 새로 만든다(아주 큰 프로젝트에서 메모리를 덜 쓴다)"
        ],
    }
}
