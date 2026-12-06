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
        SecProperties => ["Properties", "속성"],
        TitleSeq => ["Sequence: {0}", "시퀀스: {0}"],
        TitleSeqNew => ["New sequence", "새 시퀀스"],
        MnNewSequence => ["New Sequence…", "새 시퀀스…"],
        SeqIncrement => ["Increment", "증가값"],
        SeqMin => ["Minimum value", "최솟값"],
        SeqMax => ["Maximum value", "최댓값"],
        SeqCache => ["Cache size (0 = no cache)", "캐시 크기(0 = 캐시 없음)"],
        SeqCycle => ["Cycle", "순환"],
        SeqOrder => ["Order", "순서 보장(ORDER)"],
        SeqType => ["Data type", "데이터 타입"],
        SeqLast => ["Last value", "마지막 값"],
        SeqRestart => ["Restart with", "다음 값 다시 잡기"],
        NoteSeqNext => [
            "Applies to values generated from now on",
            "앞으로 만드는 값부터 적용"
        ],
        NoteSeqLast => [
            "Read from the server · read only",
            "서버에서 읽은 값 · 읽기 전용"
        ],
        NoteSeqRestart => [
            "Sets the next value · values already handed out may repeat (duplicate keys) · empty = unchanged",
            "다음 값을 다시 잡는다 · 이미 내준 값이 다시 나올 수 있다(중복 키) · 비우면 그대로"
        ],
        NoteSeqCreateOnly => [
            "Can be set for a new sequence only",
            "새 시퀀스에서만 정할 수 있다"
        ],
        TitleView => ["View: {0}", "뷰: {0}"],
        BtnOpenSource => ["Open Definition", "정의 열기"],
        OptCheckOption => ["WITH CHECK OPTION", "WITH CHECK OPTION"],
        NoteViewOption => [
            "Part of the view definition · edit it in the definition (source) tab",
            "뷰 정의의 일부 · 정의(소스) 탭에서 고친다"
        ],
        SecPartitions => ["Partitions", "파티션"],
        ColPartName => ["Partition", "파티션"],
        ColPartBound => ["Bound", "경계"],
        OptPartitionBy => ["Partition by", "파티션 방식 · 키"],
        NotePartitionBy => [
            "Method and key, e.g. RANGE (created_at) · can be set for a new table only",
            "방식과 키 — 예: RANGE (created_at) · 새 테이블에서만 정할 수 있다"
        ],
        NoteUnread => [
            "Could not be read from the server · locked",
            "서버에서 읽지 못했다 · 잠금"
        ],
        LblSqliteRebuild => [
            "SQLite: re-create the table (or view) for changes ALTER TABLE cannot make",
            "SQLite: ALTER TABLE로 못 하는 변경은 테이블(뷰)을 다시 만들어 적용"
        ],
        DescSqliteRebuild => [
            "Off = such changes stay blocked. On = the table editor builds a new table, copies the rows, drops the original and renames the new one in a single transaction. It commits only when the row count matches, no foreign key is violated and dependent views still open; otherwise everything is rolled back. Tables that use features the editor cannot reproduce (CHECK, COLLATE, AUTOINCREMENT, generated columns …) are refused. A view rename drops the view and re-creates it under the new name the same way; views that other views or triggers depend on are refused.",
            "끔 = 그런 변경은 막힌 채로 둔다. 켬 = 구조 편집기가 한 트랜잭션 안에서 새 테이블을 만들고 행을 옮긴 뒤 원본을 지우고 이름을 되돌린다. 행 수가 같고 외래 키 위반이 없고 기대는 뷰가 열릴 때만 커밋하고, 아니면 전부 되돌린다. 편집기가 재현하지 못하는 기능(CHECK · COLLATE · AUTOINCREMENT · 생성 컬럼 …)을 쓰는 테이블은 거절한다. 뷰 이름 변경도 같은 방식으로 뷰를 지우고 새 이름으로 다시 만든다 · 다른 뷰나 트리거가 기대는 뷰는 거절한다."
        ],
        NoteRebuild => [
            "This change re-creates the table: one transaction · row count, foreign keys and dependent views are verified · any failure rolls everything back",
            "이 변경은 테이블을 다시 만든다: 한 트랜잭션 · 행 수 · 외래 키 · 기대는 뷰를 검증 · 하나라도 어긋나면 전부 되돌린다"
        ],
        RebuildNoSource => [
            "Re-creation is not possible: the original definition could not be read",
            "재생성할 수 없다: 원본 정의를 읽지 못했다"
        ],
        RebuildFeature => [
            "Re-creation is not possible: the table uses {0}, which the editor cannot reproduce",
            "재생성할 수 없다: 이 테이블은 편집기가 재현하지 못하는 {0}을(를) 쓴다"
        ],
        RebuildMismatch => [
            "Re-creation is not possible: the editor could not read every {0} of the original definition",
            "재생성할 수 없다: 원본 정의의 {0}을(를) 편집기가 전부 읽지 못했다"
        ],
        RebuildNoColumns => [
            "Re-creation is not possible: no original column is left or a column has no name or type",
            "재생성할 수 없다: 남은 원본 컬럼이 없거나 이름 · 타입이 빈 컬럼이 있다"
        ],
        RebuildRenamed => [
            "Re-creation is not possible together with a table rename · apply the rename separately",
            "테이블 이름 변경과 함께는 재생성할 수 없다 · 이름 변경을 따로 적용한다"
        ],
        RebuildEdited => [
            "A table re-creation runs exactly as generated · the edited script was not applied",
            "테이블 재생성은 생성한 그대로만 실행한다 · 고친 스크립트는 적용하지 않았다"
        ],
        RebuildDone => [
            "Table re-created · {0} row(s) kept",
            "테이블을 다시 만들었다 · {0}행 유지"
        ],
        RebuildViewDone => [
            "View re-created under the new name",
            "뷰를 새 이름으로 다시 만들었다"
        ],
        RebuildViewNote => [
            "SQLite cannot rename a view: it is dropped and re-created under the new name in one transaction · any failure rolls everything back",
            "SQLite는 뷰 이름을 바꾸지 못한다: 한 트랜잭션에서 지우고 새 이름으로 다시 만든다 · 실패하면 전부 되돌린다"
        ],
        RebuildFailed => [
            "Re-creation failed and was rolled back · the original is unchanged: {0}",
            "재생성이 실패해 전부 되돌렸다 · 원본은 그대로다: {0}"
        ],
        RebuildDenied => ["Re-creation was not started: {0}", "재생성을 시작하지 않았다: {0}"],
        RebuildRollbackNeeded => [
            "⚠ Re-creation failed and the rollback also failed · run ROLLBACK on this connection now: {0}",
            "⚠ 재생성이 실패했고 되돌리기도 실패했다 · 지금 이 접속에서 ROLLBACK을 실행한다: {0}"
        ],
        FailFkStillOn => [
            "foreign key enforcement could not be turned off (nothing was changed)",
            "외래 키 강제를 끄지 못했다(아무것도 바꾸지 않았다)"
        ],
        FailRowCount => [
            "row count differs after the copy ({0} before, {1} after)",
            "옮긴 뒤 행 수가 다르다(전 {0} · 후 {1})"
        ],
        FailCountUnknown => ["the rows could not be counted", "행 수를 세지 못했다"],
        FailFkViolations => [
            "{0} foreign key violation(s) after the change",
            "변경 뒤 외래 키 위반 {0}건"
        ],
        FailViewBroken => [
            "view {0} no longer opens (it probably uses a renamed or removed column)",
            "뷰 {0}이(가) 열리지 않는다(이름을 바꿨거나 지운 컬럼을 쓰는 듯하다)"
        ],
        FailStatement => ["step {0} failed: {1}", "{0} 단계 실패: {1}"],
        DeniedNotSqlite => ["not a SQLite connection", "SQLite 접속이 아니다"],
        DeniedReadOnly => ["the connection is read-only", "읽기 전용 접속이다"],
        DeniedTxOpen => [
            "a transaction is open · commit or roll back first",
            "열린 트랜잭션이 있다 · 먼저 커밋하거나 롤백한다"
        ],
        DeniedNoSession => ["not connected", "접속이 없다"],
        RebuildFkOff => [
            "⚠ Foreign key enforcement could not be turned back on · run PRAGMA foreign_keys = ON or reconnect",
            "⚠ 외래 키 강제를 다시 켜지 못했다 · PRAGMA foreign_keys = ON을 실행하거나 다시 접속한다"
        ],
    }
}
