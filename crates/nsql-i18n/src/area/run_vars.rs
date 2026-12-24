//! 결과 탭의 실행 변수 보기(T-582 · 사용자 12-25 "실행 시 사용된 변수를 결과 그리드에 보관 · 읽기 전용 조회").

crate::area_msgs! {
    /// 결과 탭이 든 실행 변수(읽기 전용).
    RunVarsMsg: 16 {
        MnRunVars => ["Run Variables…", "실행 변수…"],
        Title => ["Variables of this result (read-only)", "이 결과의 실행 변수(읽기 전용)"],
        ColName => ["Name", "이름"],
        ColType => ["Type", "타입"],
        ColValue => ["Value", "값"],
        Note => [
            "Values bound when this result was run. Fetch more, count, value lists and export reuse them, even if the variables change later. Running the query again replaces them.",
            "이 결과를 실행할 때 묶인 값입니다. 추가 가져오기 · 건수 · 값 목록 · 내보내기는 이후 변수가 바뀌어도 이 값을 다시 씁니다. 쿼리를 다시 실행하면 새 값으로 바뀝니다."
        ],
        NoVars => [
            "This result was run without variables. Bind (:NAME) or substitution (&NAME) variables used by a query are listed here after it runs.",
            "이 결과는 변수 없이 실행됐습니다. 쿼리가 바인드(:NAME) · 치환(&NAME) 변수를 쓰면 실행한 뒤 여기에 표시됩니다."
        ],
        SqlSent => ["SQL sent to the server (substitution applied):", "서버로 보낸 SQL(치환 적용):"],
    }
}
