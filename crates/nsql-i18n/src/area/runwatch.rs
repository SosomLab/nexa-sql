//! 실행 감시 문구(docs/134 · 사용자 12-18) — 서버에서는 끝났는데 응답이 오지 않는 실행.

crate::area_msgs! {
    /// 실행 감시 — 설정 · 실행 카드 · 알림.
    RunWatchMsg: 12 {
        LblWatch => ["Check long runs on the server (s)", "긴 실행의 서버 상태 확인(초)"],
        DescWatch => [
            "While a statement runs with no response for this long, ask the server (through the explorer's connection) whether the session is still working on it, and repeat at this interval. If the session was killed, is gone, or is no longer running the statement, the run is ended instead of waiting forever. Oracle; needs SELECT on V$SESSION. 0 = off",
            "문장이 이 시간 동안 응답 없이 돌면 그 세션이 서버에서 아직 일하고 있는지 탐색기 접속으로 묻고, 같은 간격으로 되풀이합니다. 세션이 강제 종료됐거나 · 없어졌거나 · 더는 그 문장을 돌리지 않으면 끝없이 기다리지 않고 실행을 끝냅니다. Oracle · V$SESSION 조회 권한 필요 · 0 = 끔"
        ],
        Title => ["No response from the server", "서버 응답 없음"],
        CardGone => ["Session no longer exists on the server", "서버에 세션이 없음"],
        CardKilled => ["Session was killed on the server", "서버에서 세션이 강제 종료됨"],
        CardReply => ["The server finished, but the response was lost", "서버에서는 끝났으나 응답이 유실됨"],
        BodyGone => [
            "{0}: the session no longer exists on the server, so the run was ended. Uncommitted changes were rolled back by the server. The next run reconnects.",
            "{0}: 서버에 세션이 없어 실행을 끝냈습니다. 미커밋 변경은 서버가 롤백했습니다. 다음 실행 때 다시 접속합니다."
        ],
        BodyKilled => [
            "{0}: the session was killed on the server, so the run was ended. The server rolls back its uncommitted changes (this can take a while). The next run reconnects.",
            "{0}: 서버에서 세션이 강제 종료되어 실행을 끝냈습니다. 미커밋 변경은 서버가 롤백합니다(시간이 걸릴 수 있음). 다음 실행 때 다시 접속합니다."
        ],
        BodyReply => [
            "{0}: the server is no longer running this statement, but its response never arrived, so the run was ended. Whether it succeeded is unknown: changes the statement did not commit itself may not have been committed, and the old server session (SID {1}) may keep its locks until the server notices the disconnect. Check the data before running it again. The next run reconnects.",
            "{0}: 서버는 이 문장을 더는 돌리지 않는데 응답이 오지 않아 실행을 끝냈습니다. 성공 여부는 알 수 없습니다: 문장이 스스로 커밋하지 않은 변경은 커밋되지 않았을 수 있고, 이전 서버 세션(SID {1})이 잠금을 쥐고 있을 수 있습니다. 다시 실행하기 전에 데이터를 확인하세요. 다음 실행 때 다시 접속합니다."
        ],
        ReplyLostManual => [
            "{0}: the server is no longer running this statement, but its response has not arrived. This session may hold uncommitted changes, so it was left connected. Press Stop twice to drop the connection (uncommitted changes are lost).",
            "{0}: 서버는 이 문장을 더는 돌리지 않는데 응답이 오지 않았습니다. 미커밋 변경이 있을 수 있어 접속을 끊지 않았습니다. 중지를 두 번 누르면 접속을 끊습니다(미커밋 변경은 사라짐)."
        ],
        BtnKill => ["Open Kill Statement", "종료 문장 열기"],
        KillCheck => [
            "Server session left behind by the lost response. Check that it is still there and is the right one.",
            "응답이 유실돼 서버에 남은 세션입니다. 아직 있는지, 맞는 세션인지 먼저 확인하세요."
        ],
        KillNote => [
            "Ends that session: its uncommitted changes are rolled back and its locks are released. Needs the ALTER SYSTEM privilege.",
            "그 세션을 끝냅니다. 커밋하지 않은 변경은 롤백되고 잠금이 풀립니다. ALTER SYSTEM 권한이 필요합니다."
        ],
        KillOpened => [
            "Opened the kill statement in a new tab. It was not run.",
            "종료 문장을 새 탭에 열었습니다. 실행하지는 않았습니다."
        ],
        AgainTitle => ["This may already have been applied", "이미 반영됐을 수 있는 실행"],
        Again => [
            "The response to this procedure or block was lost last time, so it may already have committed its changes. Check the data first. To run it anyway, run it again the same way within {0}s.",
            "지난번 이 프로시저(블록)의 응답이 유실되어 변경이 이미 커밋됐을 수 있습니다. 데이터를 먼저 확인하세요. 그래도 실행하려면 {0}초 안에 같은 방법으로 다시 실행하세요."
        ],
        DiscLost => ["session lost on the server", "서버에서 세션 소실"],
        LogOff => [
            "{0}: long-run check turned off for this connection - {1}",
            "{0}: 이 접속에서 긴 실행 확인을 끕니다 - {1}"
        ],
    }
}
