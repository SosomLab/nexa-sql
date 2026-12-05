//! CLI `nsql project`(T-172 ③ · 영역 4) — 프로젝트 파일의 경로 변수.

crate::area_msgs! {
    /// `nsql project` 문구.
    CliProjectMsg: 4 {
        HlpCmd => ["Project files (path variables)", "프로젝트 파일(경로 변수)"],
        HlpDetail => [
            "Lists and edits the path variables of a project file (.nsql-project). A path variable is a name whose folder differs per PC; tab and folder paths under it are stored as ${var:NAME}/…. `set` stores the folder for this PC only (in the app settings - the shared file keeps its own definition), `set --shared` writes the definition into the project file. Close the project in Nexa SQL first: a running window writes its own copy of the project file and settings and can overwrite the change.",
            "프로젝트 파일(.nsql-project)의 경로 변수를 보고 고친다. 경로 변수 = PC마다 폴더가 다른 이름이고, 그 아래의 탭 · 폴더 경로는 ${var:이름}/… 꼴로 저장된다. `set`은 이 PC의 폴더만 정하고(앱 설정에 적는다 - 공유 파일의 정의는 그대로), `set --shared`는 프로젝트 파일에 정의를 적는다. 먼저 Nexa SQL에서 그 프로젝트를 닫는다: 실행 중인 창은 자기가 들고 있는 프로젝트 파일 · 설정을 다시 써서 바꾼 내용을 덮을 수 있다."
        ],
        HlpArgList => ["List variables: definition in the file, folder on this PC, status (ok · missing · undefined) and use count", "변수 목록: 파일의 정의 · 이 PC의 폴더 · 상태(ok · missing · undefined) · 쓰임 수"],
        HlpArgSet => ["Set the folder for this PC (the folder must exist) · --shared = write the definition into the project file", "이 PC의 폴더를 정한다(있는 폴더여야 한다) · --shared = 프로젝트 파일에 정의를 적는다"],
        HlpArgUnset => ["Remove this PC's folder · --shared = remove the definition from the project file", "이 PC의 폴더를 지운다 · --shared = 프로젝트 파일에서 정의를 지운다"],
        ErrNotProject => ["Not a project file (.nsql-project): {0}", "프로젝트 파일(.nsql-project)이 아님: {0}"],
        ErrRead => ["Cannot read {0}: {1}", "{0}을(를) 읽을 수 없음: {1}"],
        ErrWrite => ["Cannot write {0}: {1}", "{0}에 쓸 수 없음: {1}"],
        ErrFormat => ["{0} is not a project file this version can edit: {1}", "{0}은(는) 이 판이 고칠 수 있는 프로젝트 파일이 아님: {1}"],
        ErrNewer => ["Project file version {0} is newer than this version supports - update Nexa SQL.", "프로젝트 파일 버전 {0}은(는) 이 판이 아는 것보다 새롭습니다 - Nexa SQL을 갱신하세요."],
        ErrName => ["Variable names may use letters, digits, '_', '-' and '.' only: {0}", "변수 이름에는 글자 · 숫자 · '_' · '-' · '.'만 쓸 수 있습니다: {0}"],
        ErrValue => ["The definition must be a folder path (relative to the project file, ${userHome}/…, or absolute) - it cannot point to another variable or a project folder.", "정의는 폴더 경로여야 합니다(프로젝트 파일 기준 상대 · ${userHome}/… · 절대) - 다른 변수나 등록 폴더를 가리킬 수 없습니다."],
        ErrNotDir => ["Not a folder on this PC: {0}", "이 PC에 없는 폴더: {0}"],
        ErrBadChar => ["A folder path containing '|' cannot be stored.", "'|'가 든 폴더 경로는 저장할 수 없습니다."],
        ErrNoDef => ["{0} has no definition in the project file.", "{0}은(는) 프로젝트 파일에 정의가 없습니다."],
        ErrNoPc => ["{0} has no folder set for this PC.", "{0}은(는) 이 PC에서 정한 폴더가 없습니다."],
        ErrSyntax => ["Expected NAME=FOLDER.", "이름=폴더 꼴이어야 합니다."],
        ErrId => ["Cannot create a project id: {0}", "프로젝트 고유 번호를 만들 수 없음: {0}"],
        OkSetPc => ["{0} on this PC: {1}", "이 PC의 {0}: {1}"],
        OkSetShared => ["{0} in the project file: {1}", "프로젝트 파일의 {0}: {1}"],
        OkUnsetPc => ["Removed this PC's folder for {0}.", "{0}의 이 PC 폴더를 지웠습니다."],
        OkUnsetShared => ["Removed the definition of {0} from the project file.", "프로젝트 파일에서 {0}의 정의를 지웠습니다."],
        NoteId => ["The project file had no id; one was added so this PC's folders can be matched to it.", "프로젝트 파일에 고유 번호가 없어 새로 적었습니다(이 PC의 폴더를 이 파일과 잇는 열쇠)."],
        NoteStillUsed => ["{0} path(s) in the file still use ${var:{1}} - the app asks for its folder when the project is opened.", "파일의 경로 {0}개가 아직 ${var:{1}}을(를) 씁니다 - 프로젝트를 열 때 앱이 폴더를 묻습니다."],
        NoVars => ["No path variables.", "경로 변수가 없습니다."],
    }
}
