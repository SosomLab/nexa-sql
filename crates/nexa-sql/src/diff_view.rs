//! ★ 2-pane diff 뷰어(T-283 2단계 · docs/19 §6-2 · 10-09): 왼쪽 = 편집기 문장(정규화) · 오른쪽 = 서버 DDL(정규화) · 행 정렬 =
//! nexa-ctl `diff::align`(맞은편 빈 행 채움) · 줄 배경 = **편집기에만** `ok`(초록 · a쪽 = `RowKind::Delete`) · **서버에만** `danger`
//! (빨강 · b쪽 = `RowKind::Insert`) · 변경 `warn`(테마 토큰 · 알파 · 협업 V1 bin111 ② = 종전 Insert/Delete를 그대로 초록/빨강에 붙여
//! 뒤집혀 보였다) · 스크롤 동기(한쪽을 움직이면 다른 쪽도 같은 첫 줄) · 머리 줄 = 일치/N군데 다름 + 지금 덩어리 `k/N` + 둘째 줄에 칸
//! 라벨(편집기 | 서버 · 종전엔 본문 위에 겹쳐 그렸다 · bin111 (b)) · 다음/이전 덩어리(`compare.next`/`compare.prev`).
//! 비교는 정규화한 줄로 하되 **보이는 글은 원문 줄**(들여쓰기 유지 · bin111 (c)) — `set`이 비교용·표시용 둘을 받는다(길이 같음).
//! 본문 상자 둘은 읽기 전용 TextBox(선택·복사·검색은 상자 몫) — 같은 부품을 19 §1(두 버퍼 비교)·§3(시점 캐시)도 쓸 수 있게 nexa-sql
//! 안에서는 이 모듈 하나만 안다.

use nexa_ctl::diff::{self, Hunk, Row, RowKind};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::{Control, InputEvent, Invalidations, TextBox, Widget};
use nsql_i18n::{t, tf, Msg};

pub(crate) struct DiffView {
    bounds: Rect,
    scale: f32,
    left: TextBox,
    right: TextBox,
    rows: Vec<Row>,
    hunks: Vec<Hunk>,
    cur: Option<usize>,
    /// 머리 줄 글(일치 / N군데 다름 · 대상 이름).
    head: String,
    /// 왼쪽/오른쪽 라벨(예 "편집기" · "서버").
    labels: (String, String),
    /// ★ 머리 줄 덧말(T-283 2단계 · 11-07): 정적 선언 차이 요약(`컬럼: +1 −0 ~2` …) — `set`이 비우고 `set_note`가 채운다.
    note: String,
    /// 마지막으로 사건을 받은 쪽(스크롤 동기의 주도권).
    last_side: bool,
    /// 머리 줄 오른쪽에 비워 둘 폭(px · 담는 쪽의 버튼 자리 · 기본 0).
    head_reserve: i32,
}

impl Default for DiffView {
    fn default() -> Self {
        let mk = || {
            let mut tb = TextBox::new("").with_multiline();
            tb.set_read_only(true);
            tb
        };
        Self {
            bounds: Rect::default(),
            scale: 1.0,
            left: mk(),
            right: mk(),
            rows: Vec::new(),
            hunks: Vec::new(),
            cur: None,
            head: String::new(),
            labels: (String::new(), String::new()),
            note: String::new(),
            last_side: false,
            head_reserve: 0,
        }
    }
}

impl DiffView {
    fn s(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// 내용을 넣는다 — `a`/`b` = 비교용(정규화) 줄 · `a_show`/`b_show` = 그 줄의 표시용 원문(같은 길이 · 아니면 비교용을 보인다) ·
    /// 제목 · 라벨. 행 정렬 · 양쪽 본문(빈 행 = "") · 색조 · 덩어리.
    pub(crate) fn set(
        &mut self,
        a: &[String],
        b: &[String],
        a_show: &[String],
        b_show: &[String],
        obj: &str,
        labels: (String, String),
    ) {
        let rows = diff::align(a, b);
        let a_show = if a_show.len() == a.len() { a_show } else { a };
        let b_show = if b_show.len() == b.len() { b_show } else { b };
        self.set_rows(rows, a_show, b_show, obj, labels);
    }

    /// ★ 이미 정렬된 행을 **그대로** 넣는다(C-1 hunk 팝업 2차 · 11-10): 전체 본문을 한 번 정렬한 행 중 한 구간만 잘라 넘기면
    ///   조각을 다시 정렬할 때 생기던 분류 차이(이웃 덩어리의 지운 줄이 Replace로 묶임)가 없다. `a_show`/`b_show` = 행의 index가
    ///   가리키는 **전체** 줄 목록.
    pub(crate) fn set_rows(
        &mut self,
        rows: Vec<diff::Row>,
        a_show: &[String],
        b_show: &[String],
        obj: &str,
        labels: (String, String),
    ) {
        self.rows = rows;
        self.hunks = diff::hunks(&self.rows);
        self.cur = (!self.hunks.is_empty()).then_some(0);
        let lt: Vec<&str> = self
            .rows
            .iter()
            .map(|r| r.a.and_then(|i| a_show.get(i)).map_or("", String::as_str))
            .collect();
        let rt: Vec<&str> = self
            .rows
            .iter()
            .map(|r| r.b.and_then(|j| b_show.get(j)).map_or("", String::as_str))
            .collect();
        self.left.set_text(&lt.join("\n"));
        self.right.set_text(&rt.join("\n"));
        self.left.goto_line(1);
        self.right.goto_line(1);
        self.labels = labels;
        self.note.clear();
        let n = self.hunks.len();
        self.head = if n == 0 {
            tf(Msg::CompareHeadSame, &[obj])
        } else {
            tf(Msg::CompareHeadDiff2, &[obj, &n.to_string()])
        };
    }

    pub(crate) fn hunk_count(&self) -> usize {
        self.hunks.len()
    }

    /// 정렬된 행 수(양쪽 합친 표시 행 · 팝업 높이 계산 · C-1 hunk 팝업 11-10).
    /// 칸 상자의 실제 줄 높이(첫 그리기 뒤 유효 · hunk 팝업 높이 자가 보정 · 11-10).
    pub(crate) fn line_h(&self) -> i32 {
        self.left.line_h()
    }

    pub(crate) fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// 머리글 덮어쓰기(기본 = `CompareHeadDiff2`의 DB 비교 문구 · hunk 팝업은 HEAD/편집기 범례로 바꾼다).
    /// 머리 줄 오른쪽에 비워 둘 폭(px · 담는 쪽의 버튼 자리).
    pub(crate) fn set_head_reserve(&mut self, px: i32) {
        self.head_reserve = px.max(0);
    }

    pub(crate) fn set_head(&mut self, head: String) {
        self.head = head;
    }

    /// 머리 줄 덧말(선언 차이 요약 · T-283 2단계).
    pub(crate) fn set_note(&mut self, note: String) {
        self.note = note;
    }

    /// 진단 덤프(`compare.dump`): 행 종류 요약(`editor_only` = 왼쪽(a)에만 · `server_only` = 오른쪽(b)에만) + 덩어리 범위.
    pub(crate) fn dump(&self) -> String {
        let (mut e, mut i, mut d, mut r) = (0, 0, 0, 0);
        for row in &self.rows {
            match row.kind {
                RowKind::Equal => e += 1,
                RowKind::Insert => i += 1,
                RowKind::Delete => d += 1,
                RowKind::Replace => r += 1,
            }
        }
        let hs: Vec<String> = self
            .hunks
            .iter()
            .map(|h| {
                format!(
                    "rows {}..{} a {}..{} b {}..{}",
                    h.rows.start, h.rows.end, h.a.start, h.a.end, h.b.start, h.b.end
                )
            })
            .collect();
        format!(
            "rows={} equal={e} editor_only={d} server_only={i} replace={r} hunks={} cur={:?}\n{}",
            self.rows.len(),
            self.hunks.len(),
            self.cur,
            hs.join("\n")
        )
    }

    /// 다음/이전 덩어리로(머리 줄 `k/N` · 양쪽을 그 행으로 스크롤).
    pub(crate) fn step(&mut self, forward: bool) -> bool {
        if self.hunks.is_empty() {
            return false;
        }
        let n = self.hunks.len();
        let k = match (self.cur, forward) {
            (None, _) => 0,
            (Some(k), true) => (k + 1) % n,
            (Some(k), false) => (k + n - 1) % n,
        };
        self.cur = Some(k);
        let row = self.hunks[k].rows.start;
        // 덩어리 첫 행이 화면 위에서 3번째쯤 오게.
        let top = row.saturating_sub(3);
        self.left.set_vscroll_top(top);
        self.right.set_vscroll_top(top);
        self.left.goto_line(row + 1);
        self.right.goto_line(row + 1);
        true
    }

    /// 줄 색조 — 왼쪽(a = 편집기)에만 있는 줄(`Delete`) = 초록 · 오른쪽(b = 서버)에만(`Insert`) = 빨강 · 변경 = 노랑(머리 줄 범례와 같다).
    fn tints(&self, th: &Theme) -> Vec<Option<(nexa_ctl::theme::Color, f32)>> {
        self.rows
            .iter()
            .map(|r| match r.kind {
                RowKind::Equal => None,
                RowKind::Delete => Some((th.ok, 0.18)),
                RowKind::Insert => Some((th.danger, 0.18)),
                RowKind::Replace => Some((th.warn, 0.20)),
            })
            .collect()
    }

    /// 두 칸의 줄 간격을 편집기와 같게(hunk 팝업 높이 = 행 수 × 편집기 줄 높이가 맞아떨어지게 · 11-10 협업 관찰 ②).
    pub(crate) fn set_line_spacing(&mut self, spacing: nexa_ctl::LineSpacing, font_px: f32) {
        self.left.set_line_spacing(spacing, font_px);
        self.right.set_line_spacing(spacing, font_px);
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        self.scale = scale;
        // 안쪽 두 칸에도 같은 배율을(T-578 A2 — 빠져 있어 고배율에서 칸 안쪽 치수가 배율 1로 남았다).
        self.left.set_scale(scale);
        self.right.set_scale(scale);
    }

    pub(crate) fn set_focused(&mut self, on: bool) {
        self.left.set_focused(on && !self.last_side);
        self.right.set_focused(on && self.last_side);
    }

    pub(crate) fn popup_open(&self) -> bool {
        self.left.popup_open() || self.right.popup_open()
    }

    /// 열린 편집 메뉴의 사각형(우클릭 메뉴 배타 비트 `menu_hit_bits` · 없으면 빈 사각형).
    pub(crate) fn popup_bounds(&self) -> Rect {
        if self.left.popup_open() {
            self.left.popup_bounds()
        } else if self.right.popup_open() {
            self.right.popup_bounds()
        } else {
            Rect::default()
        }
    }

    pub(crate) fn close_popup(&mut self) {
        self.left.close_menu();
        self.right.close_menu();
    }

    /// 머리 높이 = 결과 줄 + 칸 라벨 줄.
    fn head_h(&self) -> i32 {
        self.s(24.0) + self.label_h()
    }

    fn label_h(&self) -> i32 {
        self.s(18.0)
    }

    fn pane_rects(&self) -> (Rect, Rect) {
        let b = self.bounds;
        let gap = self.s(6.0);
        let y = b.y + self.head_h();
        let h = (b.h - self.head_h()).max(0);
        let w = ((b.w - gap) / 2).max(0);
        (
            Rect::new(b.x, y, w, h),
            Rect::new(b.x + w + gap, y, b.w - w - gap, h),
        )
    }

    pub(crate) fn paint(&mut self, dc: &mut dyn DrawCtx, th: &Theme) {
        let b = self.bounds;
        if b.w <= 0 || b.h <= 0 {
            return;
        }
        dc.fill_rect(b, th.panel_bg);
        // 머리 줄: 결과 글 + 덩어리 위치 + 라벨.
        dc.select_font(FontSlot::Base, false);
        // 결과 글은 첫 줄(24px) 가운데 — 머리 전체(결과 줄 + 라벨 줄) 가운데에 두면 라벨 줄과 겹친다(협업 V1 bin112 (b)).
        let hy = dc.text_center_y(b.y, self.s(24.0));
        let pos = match (self.cur, self.hunks.len()) {
            (Some(k), n) if n > 0 => format!(" · {}/{n}", k + 1),
            _ => String::new(),
        };
        let note = if self.note.is_empty() {
            String::new()
        } else {
            format!(" · {}", self.note)
        };
        let head = format!("{}{pos}{note} · {}", self.head, t(Msg::CompareHeadKeys));
        // 머리 줄 오른쪽에 담는 쪽이 버튼을 두면 그 폭만큼 글을 자른다(`set_head_reserve` · 덩어리 팝업 [되돌리기]).
        let clip = Rect::new(b.x, b.y, (b.w - self.head_reserve).max(0), self.s(24.0));
        dc.text(b.x + self.s(8.0), hy, clip, &head, th.text);
        // 상자 둘(동기 스크롤 · 색조).
        let (lr, rr) = self.pane_rects();
        // 칸 라벨 줄(둘째 머리 줄 · 각 칸 위 왼쪽 · 흐림) — 본문 위에 겹치지 않는다.
        dc.select_font(FontSlot::Status, false);
        let ly = b.y + self.s(24.0);
        for (r, lab) in [(lr, &self.labels.0), (rr, &self.labels.1)] {
            if lab.is_empty() || r.w <= 0 {
                continue;
            }
            let lb = Rect::new(r.x, ly, r.w, self.label_h());
            let cy = dc.text_center_y(lb.y, lb.h);
            dc.text(r.x + self.s(8.0), cy, lb, lab, th.text_dim);
        }
        dc.select_font(FontSlot::Base, false);
        let tints = self.tints(th);
        let mut inv = Invalidations::default();
        self.left.set_row_tints(tints.clone());
        self.right.set_row_tints(tints);
        self.left.set_bounds(lr, &mut inv);
        self.right.set_bounds(rr, &mut inv);
        // 주도권 쪽의 첫 줄을 다른 쪽에(사건 뒤 · 그리기 직전).
        if self.last_side {
            let top = self.right.vscroll_top();
            self.left.set_vscroll_top(top);
        } else {
            let top = self.left.vscroll_top();
            self.right.set_vscroll_top(top);
        }
        self.left.paint(dc, th);
        self.right.paint(dc, th);
    }

    /// 팝업(우클릭 편집 메뉴)을 맨 위에.
    pub(crate) fn paint_popup(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        self.left.paint_popup(dc, th);
        self.right.paint_popup(dc, th);
    }

    /// 사건 — 포인터는 그 아래 상자로 · 키는 주도권 쪽으로. 다시 그려야 하면 true.
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        let mut inv = Invalidations::default();
        if self.popup_open() {
            if self.left.popup_open() {
                self.left.on_event(ev, &mut inv);
            } else {
                self.right.on_event(ev, &mut inv);
            }
            return true;
        }
        let (lr, rr) = self.pane_rects();
        let at = |x: i32, y: i32| -> Option<bool> {
            let p = Point { x, y };
            if lr.contains(p) {
                Some(false)
            } else if rr.contains(p) {
                Some(true)
            } else {
                None
            }
        };
        match *ev {
            InputEvent::MouseDown { x, y, .. } | InputEvent::RightDown { x, y } => {
                let Some(side) = at(x, y) else { return false };
                self.last_side = side;
                self.left.set_focused(!side);
                self.right.set_focused(side);
                if side {
                    self.right.on_event(ev, &mut inv);
                } else {
                    self.left.on_event(ev, &mut inv);
                }
                true
            }
            InputEvent::MouseMove { x, y } | InputEvent::MouseUp { x, y } => {
                // 드래그 선택은 주도권 쪽이 받는다(상자 밖으로 나가도).
                let side = at(x, y).unwrap_or(self.last_side);
                if side {
                    self.right.on_event(ev, &mut inv);
                } else {
                    self.left.on_event(ev, &mut inv);
                }
                true
            }
            InputEvent::Wheel { .. } | InputEvent::HWheel { .. } => {
                if self.last_side {
                    self.right.on_event(ev, &mut inv);
                } else {
                    self.left.on_event(ev, &mut inv);
                }
                true
            }
            _ => {
                if self.last_side {
                    self.right.on_event(ev, &mut inv);
                } else {
                    self.left.on_event(ev, &mut inv);
                }
                true
            }
        }
    }

    /// 휠이 어느 상자 위인지 갱신(호스트가 MouseMove 없이 휠만 줄 때).
    pub(crate) fn note_pointer(&mut self, p: Point) {
        let (lr, rr) = self.pane_rects();
        if lr.contains(p) {
            self.last_side = false;
        } else if rr.contains(p) {
            self.last_side = true;
        }
    }

    /// 읽기 전용 상자의 편집 메뉴 동작(복사 등)을 호스트에 넘긴다.
    pub(crate) fn take_edit_ctx(&mut self) -> Option<nexa_ctl::EditCtxAction> {
        self.left
            .take_edit_ctx()
            .or_else(|| self.right.take_edit_ctx())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_string()).collect()
    }

    /// 행 정렬 → 양쪽 본문 줄 수 같음 · 덩어리 이동이 순환 · 덤프 요약.
    #[test]
    fn set_and_step() {
        let mut v = DiffView::default();
        let a = s(&["a", "b", "c"]);
        let b = s(&["a", "X", "c", "d"]);
        v.set(&a, &b, &a, &b, "T", ("L".into(), "R".into()));
        // 양쪽 본문 줄 수 같음(맞은편 빈 행 채움 · 끝 빈 행도 세야 하므로 `split`).
        assert_eq!(
            v.left.text().split('\n').count(),
            v.right.text().split('\n').count()
        );
        assert_eq!(v.left.text().split('\n').count(), 4);
        assert_eq!(v.hunk_count(), 2);
        assert_eq!(v.cur, Some(0));
        assert!(v.step(true));
        assert_eq!(v.cur, Some(1));
        assert!(v.step(true));
        assert_eq!(v.cur, Some(0), "순환");
        assert!(v.step(false));
        assert_eq!(v.cur, Some(1));
        assert!(v
            .dump()
            .starts_with("rows=4 equal=2 editor_only=0 server_only=1 replace=1 hunks=2"));
        let one = s(&["a"]);
        v.set(&one, &one, &one, &one, "T", ("L".into(), "R".into()));
        assert_eq!(v.hunk_count(), 0);
        assert!(!v.step(true));
    }

    /// 표시용 원문은 보이고 비교는 정규화 줄로(들여쓰기만 다른 두 줄 = Equal · 본문엔 원문 들여쓰기 그대로) · 편집기에만 있는 줄 =
    /// `Delete`(a쪽) = 초록 범례 쪽(`editor_only`).
    #[test]
    fn show_original_compare_normalized() {
        let mut v = DiffView::default();
        let a = s(&["x", "y", "extra"]);
        let b = s(&["x", "y"]);
        let a_show = s(&["  x", "    y", "extra"]);
        let b_show = s(&["x", "\ty"]);
        v.set(&a, &b, &a_show, &b_show, "T", ("L".into(), "R".into()));
        assert!(v
            .dump()
            .starts_with("rows=3 equal=2 editor_only=1 server_only=0"));
        assert_eq!(v.left.text(), "  x\n    y\nextra");
        assert_eq!(v.right.text(), "x\n\ty\n");
        // 길이가 다른 표시용은 무시(비교용을 보인다).
        v.set(
            &a,
            &b,
            &s(&["only-one"]),
            &b_show,
            "T",
            ("L".into(), "R".into()),
        );
        assert_eq!(v.left.text(), "x\ny\nextra");
    }
}
