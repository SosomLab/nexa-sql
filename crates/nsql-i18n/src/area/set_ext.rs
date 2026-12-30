//! 설정 범주 "Extension manager"의 새 문구(영역 5 · T-166 ② 확장 장식 · docs/131).

crate::area_msgs! {
    /// 확장 관리자 설정 문구.
    SetExtMsg: 5 {
        LblExtDecorations => ["Extension decorations", "확장 장식"],
        DescExtDecorations => [
            "Let extensions mark ranges of the text (fill · underline · squiggly line · outline) · off = existing marks are removed and new requests are ignored",
            "확장이 본문의 범위에 표시(채움 · 밑줄 · 물결 · 외곽선)를 얹게 한다 · 끔 = 있던 표시를 지우고 새 요청을 받지 않는다"
        ],
        StExtEventTooLarge => [
            "Skipped in this document: it is too large for the extension's event handler (execution budget used up) · close and reopen the document to try again",
            "이 문서에서는 건너뜁니다: 확장의 사건 처리기가 다루기에 너무 큽니다(실행 한도를 다 씀) · 문서를 닫았다 다시 열면 다시 시도합니다"
        ],
        LblExtEventFuel => ["Extension event budget (fuel)", "확장 사건 실행 한도(연료)"],
        DescExtEventFuel => [
            "How much work an extension's event handler may do per event (WebAssembly fuel) · raise it when an extension reports that a document is too large · raising it also raises the time one event may take (50 ms at the default, up to 500 ms) · applies to documents opened afterwards",
            "확장의 사건 처리기가 사건 한 번에 할 수 있는 일의 양(WebAssembly 연료) · 확장이 문서가 너무 크다고 알리면 올린다 · 값을 올리면 사건 하나가 쓸 수 있는 시간도 같이 늘어난다(기본 50 ms · 최대 500 ms) · 그 뒤에 연 문서부터 적용"
        ],
        LblExtViewChars => ["Visible-range hint from (characters)", "보이는 범위만 알리는 문서 크기(글자)"],
        DescExtViewChars => [
            "In documents with at least this many characters the app tells extensions which part is visible, and again after scrolling, so they can work on that part only · 0 = off",
            "이 글자 수 이상인 문서에서는 앱이 확장에 지금 보이는 부분을 알려 주고 스크롤 뒤에도 다시 알려 그 부분만 처리할 수 있게 한다 · 0 = 끔"
        ],
        LblExtDecorationMax => ["Decorations per extension (ranges)", "확장당 장식 수(범위)"],
        DescExtDecorationMax => [
            "The most ranges one extension may mark in one document, all of its layers together · requests beyond it keep only the first ranges",
            "확장 하나가 한 문서에 표시할 수 있는 범위의 최대 수(그 확장의 층 전부 합) · 넘는 요청은 앞에서부터만 받는다"
        ],
    }
}
