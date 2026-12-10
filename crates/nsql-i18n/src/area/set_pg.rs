//! 설정 범주 "DBMS · PostgreSQL"의 새 문구(T-566 · 결과 열 타입 조회).

crate::area_msgs! {
    /// PostgreSQL 설정 문구.
    SetPgMsg: 11 {
        LblDescribeTypes => ["PostgreSQL result column types", "PostgreSQL 결과 열 타입 조회"],
        DescDescribeTypes => [
            "A query without bind variables returns every value as text and no column types, so number columns were filtered and sorted as text. On = after opening the server cursor, ask the server for the column types once (two extra round trips per query — a savepoint and the type lookup; no statement is executed) so number and date columns compare correctly. Off = no extra round trip (columns are treated as text). Applies from the next statement",
            "바인드 변수 없는 조회는 값이 전부 글로 오고 열 타입이 오지 않아, 수 열의 필터 · 정렬이 글자 순이 됩니다. 켬 = 서버 커서를 연 뒤 열 타입을 한 번 묻습니다(조회마다 왕복 2회 = 세이브포인트 + 타입 조회 · 실행하는 문장은 없음) → 수 · 날짜 열을 제대로 비교합니다. 끔 = 추가 왕복 없음(열을 글로 취급). 다음 문장부터 적용"
        ],
    }
}
