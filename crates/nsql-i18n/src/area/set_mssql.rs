//! 설정 범주 "DBMS · SQL Server"의 새 문구(영역 1 · T-550 2단계의 첫 영역 · T-157).

crate::area_msgs! {
    /// SQL Server 설정 문구.
    SetMssqlMsg: 1 {
        LblTls => ["SQL Server certificate check", "SQL Server 인증서 검증"],
        DescTls => [
            "trust = accept any server certificate (self-signed servers work · no protection against an impostor server) · verify = check the certificate chain and the host name, and always encrypt the whole session · ?tls=verify_identity in the connection string wins · next connection",
            "trust = 서버 인증서를 그대로 믿음(자체 서명 서버 접속 가능 · 가짜 서버를 막지 못함) · verify = 인증서 사슬과 호스트 이름을 검증하고 항상 전 구간 암호화 · 접속 문자열 ?tls=verify_identity가 우선 · 다음 접속부터"
        ],
        LblTlsCa => ["SQL Server CA certificate file", "SQL Server CA 인증서 파일"],
        DescTlsCa => [
            "One CA certificate (.pem · .crt · .der) trusted in addition to the system store when the check is verify (empty = system store only) · ?tls_ca= in the connection string wins",
            "검증(verify)일 때 시스템 저장소에 더해 믿을 CA 인증서 하나(.pem · .crt · .der · 비우면 시스템 저장소만) · 접속 문자열 ?tls_ca=가 우선"
        ],
        ValTlsTrust => ["Trust the server certificate", "서버 인증서 신뢰"],
        ValTlsVerify => ["Verify the server certificate", "서버 인증서 검증"],
        LblDbKeep => ["SQL Server: databases kept after switching", "SQL Server: 전환 뒤 보관할 데이터베이스 수"],
        DescDbKeep => [
            "After USE (or the unit menu) switches the database, the object lists of the databases you left are kept so that coming back shows them at once and refreshes them in the background · columns and details are read again on demand · 0 = keep nothing (clear and read again) · kept lists are dropped on disconnect",
            "USE(또는 작업 단위 메뉴)로 데이터베이스를 바꾼 뒤, 떠난 데이터베이스의 객체 목록을 보관해 되돌아오면 바로 보이고 뒤에서 다시 읽습니다 · 컬럼 · 상세는 필요할 때 다시 읽음 · 0 = 보관하지 않음(비우고 다시 읽음) · 접속을 끊으면 보관분을 버림"
        ],
    }
}
