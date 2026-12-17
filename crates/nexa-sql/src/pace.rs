//! 다시 그리기 박자(T-575 · T-576) — 움직이는 표시(진행 막 · 경과 시간)를 **정한 간격마다만** 다시 그리게 하는 작은 부품.
//!
//! 왜: 호스트 루프는 그리기가 끝나면 곧바로 틱을 다시 부른다. 틱이 "보이는 동안 늘 다시 그리기"를 하면 그리기 → 틱 → 그리기가 쉬지 않고
//! 돌아 CPU 한 코어를 쓴다(같은 꼴을 실행 카드 · 토스트 · 접속 중 막 · 파일 적재 막에서 네 번 만났다). 새 움직이는 표시는 이것을 쓴다.

use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub(crate) struct Pace {
    next: Option<Instant>,
}

impl Pace {
    /// 그릴 차례인가 — 처음이거나 앞 그리기에서 `step`이 지났으면 true(다음 차례를 잡는다).
    pub(crate) fn due(&mut self, now: Instant, step: Duration) -> bool {
        if self.next.is_some_and(|t| now < t) {
            return false;
        }
        self.next = Some(now + step);
        true
    }

    /// 다음 차례(호스트가 깨울 시각).
    pub(crate) fn next(&self) -> Option<Instant> {
        self.next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_once_per_step() {
        let (t, step) = (Instant::now(), Duration::from_millis(250));
        let mut p = Pace::default();
        assert!(p.due(t, step));
        assert!(!p.due(t, step), "그리자마자 다시 부르면 쉰다");
        assert!(!p.due(t + Duration::from_millis(249), step));
        assert_eq!(p.next(), Some(t + step));
        assert!(p.due(t + step, step));
        // 10초 동안 1 ms마다 불러도 41번만.
        let mut p = Pace::default();
        let n = (0..=10_000)
            .filter(|i| p.due(t + Duration::from_millis(*i), step))
            .count();
        assert_eq!(n, 41);
    }
}
