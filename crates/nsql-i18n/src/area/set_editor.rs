//! 설정 범주 "편집기"의 새 문구(T-593 · 동일 출현 강조의 범위 · 글자 수 상한).

crate::area_msgs! {
    /// 편집기 설정 문구.
    SetEditorMsg: 20 {
        ValHlOff => ["Off", "끔"],
        ValHlLine => ["Single-line selections", "한 줄 선택만"],
        ValHlMulti => ["Single- and multi-line selections", "한 줄 · 여러 줄 선택"],
        LblOccMaxChars => ["Occurrence highlight: max selection length", "동일 출현 강조: 선택 글자 수 상한"],
        DescOccMaxChars => [
            "Other occurrences are outlined only while the selection is at most this many characters (line breaks count). Larger values cost more while you drag a selection",
            "선택이 이 글자 수 이하일 때만 같은 글의 다른 출현에 테두리를 그립니다(줄바꿈도 한 글자). 값이 클수록 선택을 끄는 동안의 비용이 늡니다"
        ],
    }
}
