-- docs/109 §16 점검 예문(T-326) — 트랜잭션 · 루틴 호출: START TRANSACTION · SAVEPOINT · CALL.
-- statements: 6

START TRANSACTION READ WRITE;
SAVEPOINT sp1;
CALL adjust_pay(10, 'x;y');
ROLLBACK TO SAVEPOINT sp1;
CALL s1.log_note('done');
COMMIT;
