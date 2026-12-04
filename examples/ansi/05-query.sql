-- docs/109 §16 점검 예문(T-326) — 표준 질의 절: LATERAL · GROUPING SETS/ROLLUP/CUBE · WINDOW 절 · FETCH … WITH TIES.
-- 첫 층(분리 · 어휘): 문장 수와 문자열 · 주석 경계. 시험 = crates/nsql-script/tests/ansi_examples.rs
-- statements: 7

SELECT d.dept_id, x.top_pay
  FROM dept d
  JOIN LATERAL (SELECT MAX(e.pay) AS top_pay FROM emp e WHERE e.dept_id = d.dept_id) x ON 1 = 1;

SELECT dept_id, job, SUM(pay) AS pay
  FROM emp
 GROUP BY GROUPING SETS ((dept_id, job), (dept_id), ());

SELECT dept_id, job, SUM(pay) FROM emp GROUP BY ROLLUP (dept_id, job);

SELECT dept_id, job, SUM(pay) FROM emp GROUP BY CUBE (dept_id, job) HAVING SUM(pay) > 0;

-- 창 정의에 이름을 붙이는 WINDOW 절 · 세미콜론이 든 문자열은 문장을 끊지 않는다.
SELECT emp_id, 'a;b' AS note, RANK() OVER w AS rnk
  FROM emp
 WHERE note <> '-- not a comment; still a string'
WINDOW w AS (PARTITION BY dept_id ORDER BY pay DESC)
 ORDER BY rnk;

SELECT emp_id, pay FROM emp ORDER BY pay DESC FETCH FIRST 3 ROWS WITH TIES;

/* 블록 주석 안의 ; 는 문장 끝이 아니다 */
SELECT 1 FROM emp OFFSET 5 ROWS FETCH NEXT 5 ROWS ONLY;
