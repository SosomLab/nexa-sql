//! 설정 범주 "Project"의 새 문구(영역 2 · T-559).

crate::area_msgs! {
    /// 프로젝트 설정 문구.
    SetProjectMsg: 2 {
        LblGotoCacheSecs => ["Go to Anything file list reuse (s)", "Go to Anything 파일 목록 재사용(초)"],
        DescGotoCacheSecs => [
            "Keep the prepared project file list (labels and search text) between openings of Go to Anything so reopening does not rebuild it · released after this many seconds without use · 0 = rebuild every time (uses less memory on very large projects)",
            "Go to Anything을 다시 열 때 프로젝트 파일 목록(라벨 · 검색용 글)을 새로 만들지 않고 다시 쓴다 · 이 시간(초) 동안 쓰지 않으면 놓는다 · 0 = 열 때마다 새로 만든다(아주 큰 프로젝트에서 메모리를 덜 쓴다)"
        ],
        LblAskPathVars => ["Ask for missing path variables on open", "열 때 자리 없는 경로 변수 묻기"],
        DescAskPathVars => [
            "When a project is opened and it uses path variables that have no folder on this PC, open the Path Variables window so they can be set in one place · off = only a log line (the window stays available from the command palette)",
            "프로젝트를 열었을 때 이 PC에 폴더가 없는 경로 변수를 쓰고 있으면 경로 변수 창을 열어 한곳에서 정하게 한다 · 끔 = 로그 한 줄만(창은 명령 팔레트에서 열 수 있다)"
        ],
    }
}
