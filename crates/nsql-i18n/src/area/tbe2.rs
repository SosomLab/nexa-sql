//! 구조 편집기 2단계의 문구(영역 6 · T-525 · docs/132) — 저장 옵션 · 시퀀스 · 뷰 · 파티션 · SQLite 재생성.

crate::area_msgs! {
    /// 구조 편집기 2단계 문구.
    Tbe2Msg: 6 {
        SecOptions => ["Options", "옵션"],
        ColProperty => ["Property", "속성"],
        ColValue => ["Value", "값"],
        ColNote => ["Note", "설명"],
        OptTablespace => ["Tablespace", "테이블스페이스"],
        OptCompression => ["Compression", "압축"],
        OptLogging => ["Logging", "로깅"],
        OptFillFactor => ["Fill factor", "채움 비율(fillfactor)"],
        OptAccessMethod => ["Access method", "접근 방식"],
        OptEngine => ["Engine", "엔진"],
        OptRowFormat => ["Row format", "행 형식"],
        OptDefaultCharset => ["Default character set", "기본 문자셋"],
        OptDefaultCollation => ["Default collation", "기본 정렬"],
        OptAutoIncrement => ["Next AUTO_INCREMENT value", "다음 AUTO_INCREMENT 값"],
        OptFilegroup => ["Filegroup / partition scheme", "파일 그룹 / 파티션 스킴"],
        OptWithoutRowid => ["WITHOUT ROWID", "WITHOUT ROWID"],
        OptStrict => ["STRICT", "STRICT"],
        NoteCheap => [
            "Changes metadata only · applies to new rows",
            "메타만 바뀐다 · 새로 쓰는 행부터 적용"
        ],
        NoteRewrites => [
            "Rewrites the whole table · may take long and lock the table",
            "테이블 전체를 다시 쓴다 · 오래 걸리고 그동안 잠길 수 있다"
        ],
        NoteCreateOnly => ["Can be set for a new table only", "새 테이블에서만 정할 수 있다"],
        NoteReadOnly => ["Read only", "읽기 전용"],
        NoteCharset => [
            "Default for columns added later · existing columns and data are not converted",
            "앞으로 더하는 컬럼의 기본값 · 기존 컬럼과 데이터는 변환하지 않는다"
        ],
        NoteUnread => [
            "Could not be read from the server · locked",
            "서버에서 읽지 못했다 · 잠금"
        ],
    }
}
