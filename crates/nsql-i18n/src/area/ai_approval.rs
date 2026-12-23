//! AI 승인 수준(`ai.approval`) · 자동 표시의 값 없는 변수 안내(T-580 · D-602 · 사용자 12-24).

crate::area_msgs! {
    /// AI 승인 수준 설정 · 턴 끝 자동 표시 안내.
    AiApprovalMsg: 14 {
        LblApproval => ["Approval level", "승인 수준"],
        DescApproval => [
            "When the assistant must ask before acting. changes (default) = ask only before statements that change or delete database data or schema; queries run without asking and their result rows are sent to the AI service without a per-session question; app-side changes (editor text, ordinary settings, connecting) are not asked on non-production connections. app = also ask before app-side changes unless the Auto switch is on. all = also ask once per session before result rows are sent to the AI service. At every level: bulk and destructive changes need the 2-step check, production connections never auto-approve, and commit / protection settings stay with you.",
            "어시스턴트가 실행 전에 물어야 하는 범위입니다. changes(기본) = 데이터베이스의 데이터 · 스키마를 바꾸거나 지우는 문장만 묻습니다. 조회는 묻지 않고 실행하며 결과 행도 세션별 질문 없이 AI 서비스로 보냅니다. 앱 안의 변경(편집기 글 · 일반 설정 · 접속)은 비운영 접속에서 묻지 않습니다. app = 앱 안의 변경도 묻습니다(Auto 스위치를 켜면 생략). all = 결과 행을 AI 서비스로 보내기 전에도 세션마다 한 번 묻습니다. 어느 수준에서나 대량 · 파괴적 변경은 2단계 검증, 운영 접속은 자동 승인 없음, 커밋 · 보호 설정은 사용자만 합니다."
        ],
        ValChanges => ["changes - data changes only", "changes - 데이터 변경만"],
        ValApp => ["app - also app changes", "app - 앱 변경도"],
        ValAll => ["all - also row data", "all - 행 데이터도"],
        AutoShowVarsMissing => [
            "Not shown in the grid: the final query uses variables with no value ({0}). Ask the assistant to set them or use fixed values, or run the block yourself to enter them.",
            "그리드에 표시하지 않음: 최종 조회문에 값이 없는 변수가 있습니다({0}). 어시스턴트에게 값을 넣거나 고정값을 쓰라고 하거나, 블록을 직접 실행해 값을 입력하세요."
        ],
    }
}
