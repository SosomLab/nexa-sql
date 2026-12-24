//! 결과 탭의 로컬 변수 보기(T-582 · 사용자 12-25 "실행 시 사용된 변수를 결과 그리드에 보관 · 읽기 전용 조회" ·
//! 같은 날 "이름을 Show local variables로 · 목록 형태로 · 이미 있는 variables를 읽기 전용으로").

crate::area_msgs! {
    /// 결과 탭이 든 로컬 변수(읽기 전용 목록 창 = 변수 창의 읽기 전용 모드).
    RunVarsMsg: 16 {
        MnRunVars => ["Show Local Variables", "로컬 변수 보기"],
        Title => ["Local Variables (read-only)", "로컬 변수(읽기 전용)"],
        Note => [
            "Values bound when this result was run. Fetch more, count, value lists and export reuse them, even if the variables change later. Running the query again replaces them.",
            "이 결과를 실행할 때 묶인 값입니다. 추가 가져오기 · 건수 · 값 목록 · 내보내기는 이후 변수가 바뀌어도 이 값을 다시 씁니다. 쿼리를 다시 실행하면 새 값으로 바뀝니다."
        ],
        NoVars => [
            "No variables — this result was run without bind variables (:NAME).",
            "변수 없음 — 이 결과는 바인드 변수(:NAME) 없이 실행됐습니다."
        ],
    }
}
