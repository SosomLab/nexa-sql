//! 좌측 **활동 막대**(VS Code Activity Bar 차용 · 사용자 09-15) — 48px 폭의 아이콘 열.
//!
//! - 위: **패널 버튼**(오브젝트 탐색기 …) — 클릭 = 그 패널 펼침/접힘 토글 · 펼친 상태에서 다른 패널 버튼 = 패널 교체 ·
//!   같은 버튼 다시 = 접힘. 활성 패널은 왼쪽 2px 강조 띠 + 본문색 아이콘.
//! - 아래: **동작 버튼**(접속 · 환경 설정) — 패널이 아니라 명령(창 열기).
//! - 아이콘 = 코드 마스크(`toolicons` 계열 · 24px · 테마색 틴트) · hover = 본문색 · 나머지 = 흐리게.

use crate::toolicons;
use nexa_ctl::draw::DrawCtx;
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::{IconImage, InputEvent, MenuIcon};

/// 알파 마스크를 `dst`×`dst`로 **영역 평균** 축소(순수) — 원본 픽셀을 목적 픽셀 상자에 모두 넣어 평균(가는 획 보존 · 계단 없음).
pub(crate) fn box_downsample(alpha: &[u8], w: u32, h: u32, dst: u32) -> Vec<u8> {
    if w == 0 || h == 0 || dst == 0 {
        return Vec::new();
    }
    if w == dst && h == dst {
        return alpha.to_vec();
    }
    let mut out = vec![0u8; (dst * dst) as usize];
    for j in 0..dst {
        let y0 = (j * h / dst) as usize;
        let y1 = (((j + 1) * h).div_ceil(dst) as usize)
            .max(y0 + 1)
            .min(h as usize);
        for i in 0..dst {
            let x0 = (i * w / dst) as usize;
            let x1 = (((i + 1) * w).div_ceil(dst) as usize)
                .max(x0 + 1)
                .min(w as usize);
            let mut sum = 0u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    sum += u32::from(alpha[y * w as usize + x]);
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out[(j * dst + i) as usize] = (sum / n.max(1)) as u8;
        }
    }
    out
}

/// 활동 막대 폭(논리 px · VS Code 48).
pub(crate) const BAR_W: f32 = 48.0;
const ICON_PX: f32 = 24.0;
const SLOT_H: f32 = 48.0;

/// 위 묶음에서 **온전히** 들어가는 칸 수 — 막대 높이에서 아래 묶음(`bottoms`칸)을 뺀 자리에 칸 높이가 몇 번 드는가(창이 낮으면 0 ·
///   음수 · 칸 높이 0에도 안전). 그리기 · 클릭 · 툴팁이 모두 `slot_rect`를 거치므로 여기 한 곳이 기준이다(12-27 · 창 높이 300에서
///   톱니가 책갈피 위에 겹쳐 그려지고 클릭은 위 묶음이 받던 것).
fn top_fit(bar_h: i32, slot_h: i32, bottoms: i32) -> i32 {
    if slot_h <= 0 {
        return 0;
    }
    ((bar_h - slot_h * bottoms) / slot_h).max(0)
}

/// 위 묶음 `idx`번째 항목이 그려질 칸 번호(없으면 숨김) — `fit` = 들어가는 칸 수 · `active` = 활성 패널 항목의 순번. 활성 항목이
///   넘쳐서 숨을 순번이면 **마지막 보이는 칸을 활성 항목에 내준다**(그 칸의 원래 항목은 숨는다 · 12-28: 숨은 아이콘의 패널이
///   활성일 때 표시가 어디에도 없던 것). 칸이 하나도 없으면(`fit` 0) 표시할 자리가 없다 · 순수.
fn top_slot(idx: i32, active: Option<i32>, fit: i32) -> Option<i32> {
    match active {
        Some(a) if fit > 0 && a >= fit => {
            if idx == a {
                Some(fit - 1)
            } else {
                (idx < fit - 1).then_some(idx)
            }
        }
        _ => (idx < fit).then_some(idx),
    }
}

/// 아래 묶음 칸의 세로 범위(위 · 높이) — 막대 위로 넘치는 만큼 잘라 막대 안에 둔다(12-28: 막대가 칸 하나보다 낮으면 톱니 칸이
///   막대 위로 넘쳐 도구줄에 얹히던 것) · 남는 높이가 없으면 높이 0 · 순수.
fn bottom_span(bar_y: i32, bar_bottom: i32, slot_h: i32, after: i32) -> (i32, i32) {
    let y = bar_bottom - slot_h * (after + 1);
    let top = y.max(bar_y);
    (top, (y + slot_h - top).max(0))
}

pub(crate) struct ActItem {
    pub id: &'static str,
    icon: MenuIcon,
    /// 패널 버튼인가(활성 표시 대상) — 아니면 동작 버튼.
    pub panel: bool,
    /// 아래쪽 정렬(동작 버튼).
    bottom: bool,
    /// 숨김(자리도 차지하지 않는다 · 확장 아이콘 = 확장 관리자가 켜져 있을 때만 · 사용자 09-19).
    hidden: bool,
}

pub(crate) struct ActivityBar {
    bounds: Rect,
    scale: f32,
    items: Vec<ActItem>,
    /// 펼쳐진 패널 id(없으면 접힘).
    active: Option<&'static str>,
    hover: Option<usize>,
    pressed: Option<usize>,
    picked: Option<&'static str>,
}

impl ActivityBar {
    pub(crate) fn new() -> Self {
        ActivityBar {
            bounds: Rect::default(),
            scale: 1.0,
            items: vec![
                ActItem {
                    id: "view.explorer",
                    icon: toolicons::mi_act_explorer(),
                    panel: true,
                    bottom: false,
                    hidden: false,
                },
                ActItem {
                    id: "view.search",
                    icon: toolicons::mi_act_search(),
                    panel: true,
                    bottom: false,
                    hidden: false,
                },
                ActItem {
                    id: "view.project",
                    icon: toolicons::mi_act_project(),
                    panel: true,
                    bottom: false,
                    hidden: false,
                },
                // 북마크 관리자(docs/69 §6-3 · `bookmark.enabled`가 꺼지면 숨김).
                ActItem {
                    id: "view.bookmarks",
                    icon: toolicons::mi_act_bookmarks(),
                    panel: true,
                    bottom: false,
                    hidden: false,
                },
                // 문서 아웃라인(docs/76 · 문장·변수·서브프로그램 · `intel.enabled`가 꺼지면 숨김).
                ActItem {
                    id: "view.outline",
                    icon: toolicons::mi_act_outline(),
                    panel: true,
                    bottom: false,
                    hidden: false,
                },
                ActItem {
                    id: "view.extensions",
                    icon: toolicons::mi_extensions(),
                    panel: true,
                    bottom: false,
                    hidden: true,
                },
                // ★ Claude(docs/110 · 11-11 · `ai.enabled`가 꺼지면 숨김 · 팔레트 "AI assistant: Turn on").
                ActItem {
                    id: "view.ai",
                    icon: toolicons::mi_act_ai(),
                    panel: true,
                    bottom: false,
                    hidden: true,
                },
                // ★ Codex 탭(11-11 · 사용자 "클로드 탭과 Codex 탭을 따로") — 같은 패널·뷰를 제공자만 바꿔 쓴다.
                ActItem {
                    id: "view.ai_codex",
                    icon: toolicons::mi_act_codex(),
                    panel: true,
                    bottom: false,
                    hidden: true,
                },
                ActItem {
                    id: "edit.prefs",
                    icon: toolicons::mi_gear(),
                    panel: false,
                    bottom: true,
                    hidden: false,
                },
            ],
            active: None,
            hover: None,
            pressed: None,
            picked: None,
        }
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        self.scale = scale;
    }

    pub(crate) fn bounds(&self) -> Rect {
        self.bounds
    }

    /// 펼쳐진 패널(호스트가 탐색기 표시 상태와 동기).
    pub(crate) fn set_active(&mut self, id: Option<&'static str>) {
        self.active = id;
    }

    /// 항목 표시/숨김 — 바뀌었으면 true(숨기면 hover·눌림도 비운다).
    pub(crate) fn set_item_visible(&mut self, id: &str, on: bool) -> bool {
        let Some(it) = self.items.iter_mut().find(|it| it.id == id) else {
            return false;
        };
        if it.hidden != on {
            return false;
        }
        it.hidden = !on;
        self.hover = None;
        self.pressed = None;
        true
    }

    /// 눌린 항목 id(1회성).
    pub(crate) fn take_picked(&mut self) -> Option<&'static str> {
        self.picked.take()
    }

    fn s(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn slot_rect(&self, i: usize) -> Rect {
        let b = self.bounds;
        let h = self.s(SLOT_H);
        let it = &self.items[i];
        if it.hidden {
            return Rect::default();
        }
        if it.bottom {
            let bottoms_after = self.items[i + 1..]
                .iter()
                .filter(|x| x.bottom && !x.hidden)
                .count() as i32;
            let (y, hh) = bottom_span(b.y, b.bottom(), h, bottoms_after);
            if hh <= 0 {
                return Rect::default();
            }
            Rect::new(b.x, y, b.w, hh)
        } else {
            let idx = self.items[..i]
                .iter()
                .filter(|x| !x.bottom && !x.hidden)
                .count() as i32;
            // 아래 묶음은 제자리 · 그와 겹쳐 온전히 못 드는 위 묶음 칸은 없는 칸(빈 rect = 그리지도 클릭도 받지 않는다).
            let bottoms = self.items.iter().filter(|x| x.bottom && !x.hidden).count() as i32;
            // 활성 패널 항목의 순번(위 묶음 · 숨김 제외) — 넘쳐서 숨을 자리면 마지막 보이는 칸을 내준다(`top_slot`).
            let active = self.active.and_then(|id| {
                self.items
                    .iter()
                    .filter(|x| !x.bottom && !x.hidden)
                    .position(|x| x.panel && x.id == id)
                    .map(|n| n as i32)
            });
            match top_slot(idx, active, top_fit(b.h, h, bottoms)) {
                Some(slot) => Rect::new(b.x, b.y + h * slot, b.w, h),
                None => Rect::default(),
            }
        }
    }

    fn hit(&self, p: Point) -> Option<usize> {
        (0..self.items.len()).find(|&i| self.slot_rect(i).contains(p))
    }

    /// 마우스 사건(커서가 막대 안일 때 호스트가 넘긴다) — 다시 그려야 하면 true.
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        match *ev {
            InputEvent::MouseMove { x, y } => {
                let h = self.hit(Point { x, y });
                let changed = h != self.hover;
                self.hover = h;
                changed
            }
            InputEvent::MouseDown { x, y, .. } => {
                self.pressed = self.hit(Point { x, y });
                true
            }
            InputEvent::MouseUp { x, y } => {
                let up = self.hit(Point { x, y });
                if let Some(i) = self.pressed.take() {
                    if up == Some(i) {
                        self.picked = Some(self.items[i].id);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// 커서가 막대를 떠났을 때(호스트가 부른다) — hover 정리.
    pub(crate) fn clear_hover(&mut self) -> bool {
        let had = self.hover.is_some();
        self.hover = None;
        had
    }

    /// hover 중인 항목 id(툴팁용).
    pub(crate) fn hover_id(&self) -> Option<&'static str> {
        self.hover
            .and_then(|i| self.items.get(i))
            .filter(|it| !it.hidden)
            .map(|it| it.id)
    }

    /// ★ 툴팁(사용자 11-11 "좌측 아이콘에 툴팁이 없다"): hover 아이콘 **오른쪽**에 캡슐(위/아래는 이웃 아이콘을 덮는다) · 글은 호스트가
    ///   팔레트 명령 라벨로 준다 · 팝업 층(최상위)에서 부른다.
    pub(crate) fn paint_tooltip(&self, dc: &mut dyn DrawCtx, th: &Theme, label: &str) {
        let Some(i) = self.hover else { return };
        if label.is_empty() || self.items.get(i).is_none_or(|it| it.hidden) {
            return;
        }
        let slot = self.slot_rect(i);
        if slot.is_empty() {
            return; // hover 중에 창이 줄어 칸이 사라졌다
        }
        dc.select_font(nexa_ctl::draw::FontSlot::Status, false);
        let tw = dc.text_width(label);
        let lh = dc.text_height();
        let pad = self.s(6.0);
        let r = Rect::new(
            slot.right() + self.s(6.0),
            slot.y + (slot.h - (lh + pad * 2)) / 2,
            tw + pad * 2,
            lh + pad * 2,
        );
        dc.shadow(r, th.text, nexa_ctl::tokens::Elevation::Low, self.s(4.0));
        dc.fill_round_rect(r, self.s(4.0), th.panel_bg);
        dc.stroke_round_rect(r, self.s(4.0), th.border, 1.0);
        let ty = dc.text_center_y(r.y, r.h);
        dc.text(r.x + pad, ty, r, label, th.text);
    }

    pub(crate) fn paint(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        let b = self.bounds;
        if b.w <= 0 {
            return;
        }
        dc.fill_rect(b, th.chrome_bg);
        dc.fill_rect(Rect::new(b.right() - 1, b.y, 1, b.h), th.border);
        let isz = self.s(ICON_PX);
        for (i, it) in self.items.iter().enumerate() {
            if it.hidden {
                continue;
            }
            let slot = self.slot_rect(i);
            if slot.is_empty() {
                continue; // 자리가 없어 빠진 칸(강조 띠도 그리지 않는다)
            }
            let active = it.panel && self.active == Some(it.id);
            let hot = self.hover == Some(i) || self.pressed == Some(i);
            let color = if active || hot { th.text } else { th.text_dim };
            if active {
                // 선택 표시 세로줄(사용자 09-18): 두께 4(종전 2의 2배) · 위아래 3px씩 짧게(아이콘 기준 가운데 정렬은 그대로).
                let trim = self.s(3.0);
                dc.fill_rect(
                    Rect::new(
                        slot.x,
                        slot.y + trim,
                        self.s(4.0),
                        (slot.h - trim * 2).max(1),
                    ),
                    th.accent,
                );
            }
            let (r, g, bb) = color.rgb();
            // ★ 표시 크기로 먼저 **영역 평균 축소**(64 → 24·36 px)한 뒤 1:1로 그린다 — 바로 축소 그리기(이웃 4점 bilinear)는 2.7배
            //   축소에서 가는 획이 계단져 보였다(사용자 10-13 "DB 아이콘이 깨져 보인다"). 7개 × 24² = 매 그리기 수만 연산(틱 비용 0).
            let side = isz.max(1) as u32;
            let small = box_downsample(&it.icon.alpha, it.icon.w, it.icon.h, side);
            let img = IconImage::from_alpha_tinted(side, side, &small, (r, g, bb));
            let dy = i32::from(self.pressed == Some(i));
            let dst = Rect::new(
                slot.x + (slot.w - isz) / 2,
                slot.y + (slot.h - isz) / 2 + dy,
                isz,
                isz,
            );
            dc.image_scaled(dst, &img, slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(h: i32) -> ActivityBar {
        let mut a = ActivityBar::new();
        a.set_bounds(Rect::new(0, 0, 48, h), 1.0);
        a
    }

    fn visible(a: &ActivityBar) -> Vec<&'static str> {
        (0..a.items.len())
            .filter(|&i| !a.slot_rect(i).is_empty())
            .map(|i| a.items[i].id)
            .collect()
    }

    fn click(a: &mut ActivityBar, x: i32, y: i32) -> Option<&'static str> {
        a.on_event(&InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        });
        a.on_event(&InputEvent::MouseUp { x, y });
        a.take_picked()
    }

    /// 넉넉한 높이 = 기본 구성(위 다섯 + 톱니)이 전부 보인다.
    #[test]
    fn tall_bar_shows_every_item() {
        let a = bar(600);
        assert_eq!(
            visible(&a),
            [
                "view.explorer",
                "view.search",
                "view.project",
                "view.bookmarks",
                "view.outline",
                "edit.prefs"
            ]
        );
    }

    /// 창 높이 300(막대 210): 아래 묶음(톱니)은 제자리 · 톱니와 겹치는 위 묶음(책갈피 · 아웃라인)은 빠진다 — 그리기 · 클릭이 같은 칸을 쓴다.
    #[test]
    fn short_bar_drops_top_items_that_overlap_the_bottom_group() {
        let mut a = bar(210);
        assert_eq!(
            visible(&a),
            ["view.explorer", "view.search", "view.project", "edit.prefs"]
        );
        // 톱니 칸(162..210) 어디를 눌러도 톱니 — 종전엔 위 묶음(책갈피 · 아웃라인)이 받았다.
        assert_eq!(click(&mut a, 24, 186), Some("edit.prefs"));
        assert_eq!(click(&mut a, 24, 168), Some("edit.prefs"));
        assert_eq!(click(&mut a, 24, 100), Some("view.project"));
    }

    /// 어떤 높이에서도(0 · 음수 포함) 패닉 없이, 보이는 위 묶음 칸은 막대 안에 온전히 들고 아래 묶음과 겹치지 않는다.
    #[test]
    fn no_overlap_and_no_panic_at_any_height() {
        for h in -10..=700 {
            let mut a = bar(h);
            let gear = a.slot_rect(a.items.len() - 1);
            for i in 0..a.items.len() - 1 {
                let r = a.slot_rect(i);
                if r.is_empty() {
                    continue;
                }
                assert!(r.y >= 0 && r.bottom() <= gear.y, "h={h} i={i} {r:?}");
            }
            let _ = click(&mut a, 24, h / 2);
        }
    }

    #[test]
    fn top_fit_counts_whole_slots_above_the_bottom_group() {
        assert_eq!(top_fit(600, 48, 1), 11);
        assert_eq!(top_fit(210, 48, 1), 3);
        assert_eq!(top_fit(48 * 6, 48, 1), 5);
        assert_eq!(top_fit(48 * 6 - 1, 48, 1), 4);
        assert_eq!(top_fit(30, 48, 1), 0);
        assert_eq!(top_fit(-5, 48, 1), 0);
        assert_eq!(top_fit(300, 0, 1), 0);
    }
    /// 12-28: 넘쳐서 숨는 항목의 패널이 활성이면 마지막 보이는 칸을 그 항목에 내준다(표시 · 클릭 · 툴팁이 함께 따라온다).
    #[test]
    fn hidden_active_item_takes_the_last_visible_slot() {
        let mut a = bar(210); // 위 3칸 + 톱니
        let before = visible(&a);
        assert_eq!(before.len(), 4, "{before:?}");
        let tops: Vec<&'static str> = a
            .items
            .iter()
            .filter(|x| !x.bottom && !x.hidden && x.panel)
            .map(|x| x.id)
            .collect();
        let hidden = *tops
            .iter()
            .find(|id| !before.contains(id))
            .expect("숨은 패널 항목");
        a.set_active(Some(hidden));
        let after = visible(&a);
        assert_eq!(after.len(), 4, "{after:?}");
        assert!(after.contains(&hidden), "{after:?}");
        assert_eq!(&after[..2], &before[..2]);
        assert!(!after.contains(&before[2]));
        // 셋째 칸(y 96~143)을 누르면 활성 항목이 받는다.
        assert_eq!(click(&mut a, 10, 100), Some(hidden));
        // 보이는 항목이 활성이면 배치는 그대로.
        a.set_active(Some(before[0]));
        assert_eq!(visible(&a), before);
        // 순수 함수: 칸 0개면 자리가 없다 · 활성이 보이는 순번이면 그대로.
        assert_eq!(top_slot(4, Some(4), 3), Some(2));
        assert_eq!(top_slot(2, Some(4), 3), None);
        assert_eq!(top_slot(1, Some(4), 3), Some(1));
        assert_eq!(top_slot(4, Some(4), 0), None);
        assert_eq!(top_slot(1, Some(1), 3), Some(1));
        assert_eq!(top_slot(3, None, 3), None);
    }

    /// 12-28: 어떤 높이에서도 아래 묶음(톱니) 칸이 막대 밖으로 나가지 않는다 · 활성 항목이 있어도 겹치지 않는다.
    #[test]
    fn bottom_slot_never_leaves_the_bar() {
        for h in -10..300 {
            for active in [None, Some("view.outline"), Some("view.explorer")] {
                let mut a = bar(h);
                a.set_active(active);
                let rects: Vec<Rect> = (0..a.items.len())
                    .map(|i| a.slot_rect(i))
                    .filter(|r| !r.is_empty())
                    .collect();
                for r in &rects {
                    assert!(r.y >= 0 && r.bottom() <= h.max(0), "h={h} {r:?}");
                }
                for (i, r) in rects.iter().enumerate() {
                    for q in &rects[i + 1..] {
                        assert!(r.bottom() <= q.y || q.bottom() <= r.y, "h={h} {r:?} {q:?}");
                    }
                }
            }
        }
        assert_eq!(bottom_span(0, 30, 48, 0), (0, 30));
        assert_eq!(bottom_span(0, 100, 48, 0), (52, 48));
        assert_eq!(bottom_span(0, 0, 48, 0), (0, 0));
        assert_eq!(bottom_span(0, 60, 48, 1), (0, 12));
    }
}
