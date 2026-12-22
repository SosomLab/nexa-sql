// 적대 입력 말뭉치 — `tests/hostile_text.rs`(의존 크레이트의 공개 함수)와 본체 안 `src/hostile_tests.rs`가 `include!`로 함께 쓴다.

/// 끼워 넣는 글자 — 3바이트 한글 · 4바이트 이모지 · 대소문자 변환에서 바이트 길이가 바뀌는 글자(ß İ ı ǅ) · 결합 문자 · 폭 0 ·
/// ASCII가 아닌 공백(NBSP · 전각 · 줄 구분자) · `\r` · NUL · 문법 글자.
const HOSTILE: &[&str] = &[
    "한", "😀", "ß", "İ", "ı", "ǅ", "e\u{301}", "\u{200b}", "\u{a0}", "\u{3000}", "\u{2028}", "\r",
    "\0", "'", "\"", "@", ":", "%", "\\", "$",
];

/// 기능별 대표 글(문장 · 블록 · 명령 · 접속 문자열 · 경로 · 설정 · JSON · 날짜 · 필터).
const BASES: &[&str] = &[
    "SELECT a.col, b.* FROM tb a JOIN s.tb2 b ON a.id = b.id WHERE a.x = :v AND b.y = '&w' ORDER BY 1;",
    "BEGIN\n  :x := f('a', 1);\n  DBMS_OUTPUT.PUT_LINE(:x);\nEND;\n/\n",
    "EXEC sys.sp_addextendedproperty @name = N'MS_Description', @level0type = N'SCHEMA', @level0name = N'dbo';\nGO\n",
    "CREATE OR REPLACE PROCEDURE s.p(a IN NUMBER, b OUT VARCHAR2) IS BEGIN NULL; END;",
    "DEFINE x = 1\nSET SERVEROUTPUT ON\nSPOOL 'out.txt' APPEND\n@file.sql\nPROMPT hi &x\nVAR n NUMBER\n",
    "-- c\n/* c */ SELECT 'str', \"q\", [b], `m`, $$d$$, q'[x]' FROM dual WHERE a LIKE '%x_' ESCAPE '\\';",
    "INSERT INTO t (a, b) VALUES (1, 'a') RETURNING id INTO :id; UPDATE t SET a = 1; DELETE FROM t;",
    "CONNECT mssql://user:p%40ss@host:1433/db?schema=dbo&encrypt=true",
    "Driver={ODBC Driver 18};Server=tcp:host,1433;Database=db;Uid=u;Pwd=p;",
    "C:\\Users\\me\\Documents\\query 1.sql",
    "shell:Downloads/~/dir/file.name.sql",
    "editor.font_size = 12 # comment",
    "{\"a\": [1, \"b\", null, true], \"c\": {\"d\": 1.5e3}}",
    "2024-01-02 10:00:00.123 +09:00",
    "name:abc size>10k ext:sql -x \"quoted text\" a|b",
    "ALTER TABLE t ADD CONSTRAINT pk PRIMARY KEY (a); COMMENT ON COLUMN t.a IS 'x'; CREATE SEQUENCE s START WITH 1 INCREMENT BY 1;",
    "ORA-06550: line 3, column 7:\nPLS-00201: identifier 'X' must be declared\n[42S02] [Microsoft][ODBC] Invalid object name 't'. (208)",
    "1.2.3-beta+4",
];

/// 글의 "경계"(글자 종류가 바뀌는 자리 · 처음 · 끝)마다 적대 글자를 하나씩 끼운 글들 + 적대 글자만 · 빈 글.
fn corpus() -> Vec<String> {
    let class = |c: char| (c.is_alphanumeric(), c.is_whitespace());
    let mut out = vec![String::new()];
    for h in HOSTILE {
        out.push((*h).to_string());
        out.push(format!("{h}{h}"));
    }
    for base in BASES {
        out.push((*base).to_string());
        let mut cuts = vec![0, base.len()];
        let mut prev = None;
        for (i, c) in base.char_indices() {
            if prev.is_some_and(|p| p != class(c)) {
                cuts.push(i);
            }
            prev = Some(class(c));
        }
        for at in cuts {
            for h in HOSTILE {
                out.push(format!("{}{h}{}", &base[..at], &base[at..]));
            }
        }
    }
    out
}
