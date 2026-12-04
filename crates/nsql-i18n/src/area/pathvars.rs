//! 경로 변수 창(T-172 ① · 영역 3) — 프로젝트의 경로 변수를 이 PC의 폴더에 잇는 창.

crate::area_msgs! {
    /// 경로 변수 창 문구.
    PathVarsMsg: 3 {
        Win => ["Path Variables", "경로 변수"],
        MnPathVars => ["Path Variables…", "경로 변수…"],
        ColName => ["Name", "이름"],
        ColFolder => ["Folder on this PC", "이 PC의 폴더"],
        ColStatus => ["Status", "상태"],
        StOk => ["OK", "정상"],
        StOkPc => ["OK - set for this PC", "정상 - 이 PC에서 정한 값"],
        StNoFolder => ["Folder not found on this PC", "이 PC에 폴더 없음"],
        StUndefined => ["Not defined", "정의 없음"],
        Uses => ["{0} · used by {1}", "{0} · 쓰는 곳 {1}"],
        EditHint => ["Folder on this PC for the selected variable", "고른 변수의 이 PC 폴더"],
        Note => [
            "Select a variable, type or browse for its folder on this PC, then press Set. Only this PC is changed - the project file keeps its own definition.",
            "변수를 고르고 이 PC의 폴더를 적거나 찾아본 뒤 [값 넣기]를 누릅니다. 이 PC의 값만 바뀌고 프로젝트 파일의 정의는 그대로입니다."
        ],
        NoteAsk => [
            "This project uses path variables that have no folder on this PC ({0}). Set a folder for each, or close to decide later.",
            "이 프로젝트가 쓰는 경로 변수 가운데 이 PC에 폴더가 없는 것이 있습니다({0}). 각각 폴더를 정하거나, 닫고 나중에 정해도 됩니다."
        ],
        Empty => ["This project has no path variables.", "이 프로젝트에는 경로 변수가 없습니다."],
        NoProject => ["No project is open.", "열린 프로젝트가 없습니다."],
        ErrPick => ["Select a variable first.", "먼저 변수를 고르세요."],
        ErrNotDir => ["Not a folder on this PC: {0}", "이 PC에 없는 폴더: {0}"],
        ErrBadChar => ["A folder path containing '|' cannot be stored.", "'|'가 든 폴더 경로는 저장할 수 없습니다."],
    }
}
