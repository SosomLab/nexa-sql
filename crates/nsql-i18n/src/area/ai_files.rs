//! AI 파일 도구 문구(사용자 12-06 · 탭을 거치지 않는 파일 읽기 · 쓰기 + 바뀐 파일 링크).

crate::area_msgs! {
    /// AI 파일 도구 — 설정 라벨 · 승인 카드 · 대화 줄.
    AiFilesMsg: 7 {
        LblEditInTabs => ["Edit files in editor tabs", "직접 편집 탭에서 수정"],
        DescEditInTabs => [
            "off (default) = the assistant reads, creates and changes files in the background, without opening or switching editor tabs; the chat shows a link for each file it created or changed, and clicking the link opens the file in a tab. Files other than SQL are not opened or edited in tabs by the assistant. on = the assistant opens the file in an editor tab and edits it there, as before.",
            "끔(기본) = 어시스턴트가 편집 탭을 열거나 옮기지 않고 백그라운드에서 파일을 읽고 만들고 고칩니다. 만들거나 고친 파일은 대화에 링크로 나오고, 누르면 탭으로 열립니다. SQL이 아닌 파일은 어시스턴트가 탭으로 열거나 탭에서 고치지 않습니다. 켬 = 종전처럼 파일을 편집 탭으로 열어 그 탭에서 고칩니다."
        ],
        ProfileSwitched => [
            "Profile \"{0}\" no longer exists - sent with the current profile \"{1}\"",
            "프로필 \"{0}\"이(가) 없어 현재 프로필 \"{1}\"(으)로 보냈습니다"
        ],
        DoFileCreate => ["create the file {0}", "파일 {0} 만들기"],
        DoFileOverwrite => ["replace the whole file {0}", "파일 {0} 전체 바꾸기"],
        DoFileEdit => ["change part of the file {0}", "파일 {0} 일부 고치기"],
        FileCreated => ["Created", "만듦"],
        FileChanged => ["Changed", "고침"],
        FileOpenTip => ["Open this file in an editor tab", "이 파일을 편집 탭으로 열기"],
        FileMissing => ["File not found: {0}", "파일이 없습니다: {0}"],
    }
}
