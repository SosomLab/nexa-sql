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
            "Select a variable and type or browse for a folder: Set for this PC changes only this PC, Set in project file changes the shared definition. With nothing selected, NAME = folder defines a new variable.",
            "변수를 고르고 폴더를 적거나 찾아봅니다: [이 PC에 넣기]는 이 PC의 값만, [프로젝트 파일에 넣기]는 공유 정의를 바꿉니다. 고른 줄이 없으면 이름 = 폴더로 새 변수를 정의합니다."
        ],
        NoteAsk => [
            "This project uses path variables that have no folder on this PC ({0}). Set a folder for each, or close to decide later.",
            "이 프로젝트가 쓰는 경로 변수 가운데 이 PC에 폴더가 없는 것이 있습니다({0}). 각각 폴더를 정하거나, 닫고 나중에 정해도 됩니다."
        ],
        Empty => ["This project has no path variables.", "이 프로젝트에는 경로 변수가 없습니다."],
        NoProject => ["No project is open.", "열린 프로젝트가 없습니다."],
        ErrPick => ["Select a variable first.", "먼저 변수를 고르세요."],
        ErrNotDir => ["Not a folder on this PC: {0}", "이 PC에 없는 폴더: {0}"],
        ColShared => ["In project file", "프로젝트 파일의 정의"],
        BtnSetPc => ["Set for this PC", "이 PC에 넣기"],
        BtnSetShared => ["Set in project file", "프로젝트 파일에 넣기"],
        BtnRemove => ["Remove definition", "정의 지우기"],
        ErrNewSyntax => [
            "To define a new variable, click an empty area of the table and type NAME = folder.",
            "새 변수를 정의하려면 표의 빈 자리를 눌러 선택을 풀고 이름 = 폴더 꼴로 적으세요."
        ],
        ErrName => [
            "Variable names may use letters, digits, '_', '-' and '.' only: {0}",
            "변수 이름에는 글자 · 숫자 · '_' · '-' · '.'만 쓸 수 있습니다: {0}"
        ],
        ErrValue => [
            "The definition must be a folder path (relative to the project file, ${userHome}/…, or absolute) - it cannot point to another variable or a project folder.",
            "정의는 폴더 경로여야 합니다(프로젝트 파일 기준 상대 · ${userHome}/… · 절대) - 다른 변수나 등록 폴더를 가리킬 수 없습니다."
        ],
        ErrInUse => [
            "{0} is in use by open tabs or folders, so its definition cannot be moved or removed here - set its folder for this PC instead.",
            "{0}은(는) 열린 탭 · 폴더가 쓰는 중이라 여기서 정의를 다른 자리로 바꾸거나 지울 수 없습니다 - 대신 이 PC의 폴더를 정하세요."
        ],
        ErrNoDef => ["{0} has no definition in the project file.", "{0}은(는) 프로젝트 파일에 정의가 없습니다."],
        StShared => ["Path variable {0} in the project file: {1}", "프로젝트 파일의 경로 변수 {0}: {1}"],
        StRemoved => ["Path variable definition removed from the project file: {0}", "프로젝트 파일에서 경로 변수 정의를 지움: {0}"],
        ErrBadChar => ["A folder path containing '|' cannot be stored.", "'|'가 든 폴더 경로는 저장할 수 없습니다."],
    }
}
