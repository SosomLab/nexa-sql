//! 줄 번호·열·문맥 계산 — **일치가 있는 파일에서만** 실행된다(docs/36 §2 "줄 번호" 행).
//! 일치 오프셋은 오름차순이므로 마지막 위치부터 개행만 세어 나간다(파일당 한 번 훑기).

use crate::bytes::{memchr, memrchr};
use crate::Match;
use std::path::Path;
use std::sync::Arc;

/// 줄 하나의 경계(개행 제외).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LineSpan {
    start: usize,
    end: usize,
}

#[inline]
fn line_at(hay: &[u8], pos: usize) -> LineSpan {
    let start = memrchr(b'\n', &hay[..pos]).map_or(0, |i| i + 1);
    let end = memchr(b'\n', &hay[pos..]).map_or(hay.len(), |i| pos + i);
    LineSpan { start, end }
}

/// 줄의 바이트(끝의 `\r` 제외).
#[inline]
fn body(hay: &[u8], l: LineSpan) -> &[u8] {
    let b = &hay[l.start..l.end];
    b.strip_suffix(b"\r").unwrap_or(b)
}

#[inline]
fn text(hay: &[u8], l: LineSpan) -> String {
    String::from_utf8_lossy(body(hay, l)).into_owned()
}

/// 바이트 조각의 글자 수 = 화면에 나올 글([`text`]와 같은 손실 변환)의 글자 수.
fn chars_in(b: &[u8]) -> usize {
    match std::str::from_utf8(b) {
        Ok(s) => s.chars().count(),
        Err(_) => String::from_utf8_lossy(b).chars().count(),
    }
}

/// `at`이 UTF-8 글자 가운데면 그 글자의 처음으로 물린다(최대 3바이트).
fn char_floor(b: &[u8], at: usize) -> usize {
    let mut i = at.min(b.len());
    for _ in 0..3 {
        if i == 0 || i == b.len() || b[i] & 0xC0 != 0x80 {
            break;
        }
        i -= 1;
    }
    i
}

fn prev_line(hay: &[u8], l: LineSpan) -> Option<String> {
    if l.start == 0 {
        return None;
    }
    Some(text(hay, line_at(hay, l.start - 1)))
}

fn next_line(hay: &[u8], l: LineSpan) -> Option<String> {
    // 파일 끝의 개행 하나는 빈 마지막 줄로 치지 않는다.
    if l.end + 1 >= hay.len() {
        return None;
    }
    Some(text(hay, line_at(hay, l.end + 1)))
}

/// 직전 일치의 줄(같은 줄의 다음 일치는 재계산하지 않는다).
struct Current {
    span: LineSpan,
    /// 줄 전체의 글 — 상한(`clip`)을 넘는 줄이면 `None`(일치마다 둘레만 잘라 낸다).
    line: Option<Arc<str>>,
    /// 글자 수를 센 지점(줄 안 바이트 · 그때까지의 글자 수) — 일치는 오름차순이라 이어서 센다(긴 줄에서 일치 수 × 줄 길이 방지).
    counted: (usize, usize),
    before: Option<Arc<str>>,
    after: Option<Arc<str>>,
}

/// 잘라 낸 줄에서 일치 앞에 남기는 바이트(화면은 일치 앞 24글자를 보인다).
const CLIP_LEAD: usize = 200;

/// 정렬된 `(start, end)` 바이트 범위를 [`Match`]로. `sink`가 false를 돌려주면 멈춘다(취소·배치 상한).
/// `clip` > 0 = 화면용: 그보다 긴 줄(바이트)은 일치 둘레만 담고 앞뒤 문맥 줄은 만들지 않는다 · 0 = 줄 전체 + 문맥.
pub(crate) fn resolve(
    path: &Arc<Path>,
    hay: &[u8],
    spans: &[(usize, usize)],
    clip: usize,
    sink: &mut dyn FnMut(Match) -> bool,
) {
    let mut line_no = 1usize;
    let mut counted_to = 0usize; // 개행을 센 지점
    let mut cur: Option<Current> = None;
    for &(s, e) in spans {
        if s > counted_to {
            line_no += hay[counted_to..s].iter().filter(|&&b| b == b'\n').count();
            counted_to = s;
        }
        let reuse = cur
            .as_ref()
            .is_some_and(|c| s >= c.span.start && s <= c.span.end);
        if !reuse {
            let l = line_at(hay, s);
            let long = clip > 0 && body(hay, l).len() > clip;
            cur = Some(Current {
                span: l,
                line: (!long).then(|| Arc::from(text(hay, l))),
                counted: (0, 0),
                before: (clip == 0)
                    .then(|| prev_line(hay, l).map(Arc::from))
                    .flatten(),
                after: (clip == 0)
                    .then(|| next_line(hay, l).map(Arc::from))
                    .flatten(),
            });
        }
        let Some(c) = cur.as_mut() else {
            unreachable!()
        };
        let lb = body(hay, c.span);
        // `\r`을 뺀 줄 안으로(CRLF 줄에서 `.*`는 `\r`까지 걸친다).
        let rel_s = (s - c.span.start).min(lb.len());
        let rel_e = (e.min(c.span.end) - c.span.start).clamp(rel_s, lb.len());
        let (at, n) = c.counted;
        let char_col = if rel_s >= at {
            n + chars_in(&lb[at..rel_s])
        } else {
            chars_in(&lb[..rel_s])
        };
        c.counted = (rel_s, char_col);
        let (line, from, cut_chars) = match &c.line {
            Some(l) => (Arc::clone(l), 0, 0),
            None => {
                let from = char_floor(lb, rel_s.saturating_sub(CLIP_LEAD));
                let to = char_floor(lb, from + clip).max(from);
                let part: Arc<str> = Arc::from(String::from_utf8_lossy(&lb[from..to]));
                (
                    part,
                    from,
                    char_col.saturating_sub(chars_in(&lb[from..rel_s])),
                )
            }
        };
        let m = Match {
            path: Arc::clone(path),
            line_no,
            col: rel_s + 1,
            char_col,
            char_len: chars_in(&lb[rel_s..rel_e]),
            cut_chars,
            span: (
                (rel_s - from).min(line.len()),
                (rel_e - from).min(line.len()),
            ),
            line,
            before: c.before.clone(),
            after: c.after.clone(),
        };
        if !sink(m) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(hay: &[u8], spans: &[(usize, usize)]) -> Vec<Match> {
        let p: Arc<Path> = Arc::from(Path::new("x.sql"));
        let mut v = Vec::new();
        resolve(&p, hay, spans, 0, &mut |m| {
            v.push(m);
            true
        });
        v
    }

    /// 긴 줄 자르기(화면용): 일치 둘레만 · 글자 열은 줄 전체 기준 · 한글 경계에서 안 깨진다 · 짧은 줄은 그대로 공유.
    #[test]
    fn clip_keeps_a_window_around_each_match() {
        let pad = "가나다 ".repeat(500); // 한 벌 = 4글자 10바이트
        let src = format!("{pad}needle{pad}needle{pad}\nshort needle needle\n");
        let hay = src.as_bytes();
        let spans: Vec<(usize, usize)> = src
            .match_indices("needle")
            .map(|(i, w)| (i, i + w.len()))
            .collect();
        let p: Arc<Path> = Arc::from(Path::new("x"));
        let mut v = Vec::new();
        resolve(&p, hay, &spans, 1000, &mut |m| {
            v.push(m);
            true
        });
        assert_eq!(v.len(), 4);
        assert_eq!((v[0].char_col, v[0].char_len), (2000, 6));
        assert_eq!(v[1].char_col, 2000 + 6 + 2000);
        for m in &v {
            assert!(m.line.len() <= 1000);
            assert!(!m.line.contains('\u{FFFD}'));
            assert_eq!(m.line.get(m.span.0..m.span.1), Some("needle"));
            let shown: String = m
                .line
                .chars()
                .skip(m.char_col - m.cut_chars)
                .take(m.char_len)
                .collect();
            assert_eq!(shown, "needle", "자른 만큼을 빼면 화면 안 위치");
            assert!(m.before.is_none() && m.after.is_none());
        }
        assert_eq!((v[2].cut_chars, &*v[2].line), (0, "short needle needle"));
        assert!(Arc::ptr_eq(&v[2].line, &v[3].line), "같은 줄은 공유");
    }

    #[test]
    fn line_numbers_columns_and_context() {
        let hay = b"first\r\nSELECT a, a\nlast";
        let spans = [(7, 13), (14, 15), (17, 18), (19, 23)];
        let v = collect(hay, &spans);
        assert_eq!(v.len(), 4);
        assert_eq!((v[0].line_no, v[0].col), (2, 1));
        assert_eq!(&*v[0].line, "SELECT a, a");
        assert_eq!(v[0].before.as_deref(), Some("first"), "\\r 제거");
        assert_eq!(v[0].after.as_deref(), Some("last"));
        assert_eq!((v[1].line_no, v[1].col, v[1].span), (2, 8, (7, 8)));
        assert_eq!((v[2].line_no, v[2].col), (2, 11));
        assert_eq!((v[3].line_no, v[3].col), (3, 1));
        assert_eq!(v[3].before.as_deref(), Some("SELECT a, a"));
        assert_eq!(v[3].after, None);
        assert_eq!(v[0].before.as_deref(), Some("first"));
        let first = collect(hay, &[(0, 5)]);
        assert_eq!((first[0].line_no, first[0].before.is_none()), (1, true));
    }

    /// CRLF 줄에서 `.*`처럼 `\r`까지 걸치는 일치 — 범위는 `\r`을 뺀 `line`을 넘지 않는다(넘으면 받는 쪽의 자르기가 패닉).
    #[test]
    fn span_stays_inside_the_crlf_stripped_line() {
        let hay = b"ab cd\r\nnext\r\n";
        let v = collect(hay, &[(3, 6), (5, 6)]);
        for m in &v {
            assert!(m.line.get(m.span.0..m.span.1).is_some(), "{:?}", m.span);
        }
        assert_eq!((&*v[0].line, v[0].span), ("ab cd", (3, 5)));
    }

    /// UTF-8이 아닌 긴 줄(CP949 바이트 · 변환 실패) — 조각의 글자 수가 전체보다 크게 나와도 패닉 없이.
    #[test]
    fn clip_survives_invalid_utf8() {
        let p: Arc<Path> = Arc::from(Path::new("x"));
        for shift in 0..8 {
            let mut hay = vec![b'a'; shift];
            for _ in 0..800 {
                hay.extend_from_slice(&[0xF0, 0xA1, 0xB0, 0xA1]);
            }
            let at = hay.len();
            hay.extend_from_slice(b"needle");
            for clip in [50, 203, 1000] {
                resolve(&p, &hay, &[(at, at + 6)], clip, &mut |m| {
                    assert!(m.cut_chars <= m.char_col);
                    assert!(m.line.get(m.span.0..m.span.1).is_some() || m.span.1 > 0);
                    true
                });
            }
        }
    }

    #[test]
    fn sink_can_stop() {
        let hay = b"a a a a";
        let p: Arc<Path> = Arc::from(Path::new("x"));
        let mut n = 0;
        resolve(&p, hay, &[(0, 1), (2, 3), (4, 5)], 0, &mut |_| {
            n += 1;
            n < 2
        });
        assert_eq!(n, 2);
    }
}
