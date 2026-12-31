//! 북마크 관리자 패널([docs/69 §6-3~6-9](../../../docs/69-bookmarks.md) · T-167 B4a~B4c · 사용자 09-22) — 활동 막대 `view.bookmarks`.
//!
//! 뼈대 = 프로젝트 탐색기 패널과 같다(30 §2): 머리(제목 + 개수) · 필터 상자 · 행 목록(가상 스크롤).
//! 묶음 = **그룹 → 문서 → 항목**(D-172 · 그룹/문서 행은 접기/펼치기) · 정렬 = 줄 번호 · 필터 = 이름·줄 원문·문서 이름(공백 AND) ·
//! 무효 = 회색 + 사유 · 꺼진 그룹 = 흐리게. 클릭/Enter = 이동 · Ctrl+Enter = 문서 전부 멀티커서 · Delete = 제거(5초 되돌리기 토스트는
//! 호스트) · 제자리 이름 편집(항목 · 그룹) · ↑↓←→ Home End Space · Esc = 필터 비우기 → 편집기 · **우클릭 메뉴는 자리마다 다르다**(69 §6-6:
//! 항목 · 문서 · 그룹 · 빈 곳) — `ContextMenu` 하나(팝업 배치 규칙) · 바깥 클릭 = 닫고 통과.
//! 미리보기 탭·드래그 이동·메모 편집은 다음 단계(69 §11).

use crate::filterbar::{FilterBar, FilterEvent, GAP_Y};
use nexa_ctl::controls::{ContextMenu, CtxItem};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::{Control, InputEvent, Invalidations, Key as CtlKey, ScrollBars, TextBox, Widget};
use nsql_bookmarks::{Bookmark, DocKey, Group, Reason, State, Store};
use nsql_i18n::{t, tf, Msg};
use std::time::Instant;

/// 패널이 낸 요청.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BmAction {
    /// 북마크로 이동 · `permanent` = 정식 탭으로(더블클릭 · Enter · 메뉴 Open) · false = 미리보기 탭(한 번 클릭 · 프로젝트 탐색기와 같은 규칙 · 사용자 09-23).
    Goto(u64, bool),
    Remove(u64),
    Rename(u64, String),
    SelectAllInDoc(DocKey),
    Mnemonic(u64, Option<u8>),
    MoveGroup(u64, u32),
    RemoveDoc(DocKey),
    NewGroup,
    RenameGroup(u32, String),
    ToggleGroup(u32),
    DefaultGroup(u32),
    /// 그룹 삭제 — `keep_items` = 항목을 기본 그룹으로.
    DeleteGroup(u32, bool),
    RemoveInvalid,
    OpenSettings,
    /// ★ T-167 B4b 메모(10-31): 항목 메모 편집(빈 글 = 지움).
    Note(u64, String),
    /// ★ T-167 B4c(10-31): 그룹 순서 — 그룹을 `before` 앞으로(None = 맨 뒤 · 드래그).
    ReorderGroup(u32, Option<u32>),
}

#[derive(Clone, Debug)]
enum Row {
    Group {
        id: u32,
        name: String,
        enabled: bool,
        expanded: bool,
        count: usize,
    },
    Doc {
        key: DocKey,
        name: String,
        count: usize,
        expanded: bool,
        enabled: bool,
    },
    Item {
        id: u64,
        enabled: bool,
    },
}

/// 다시 만든 목록에서 선택을 되찾는 열쇠(사용자 10-20 "← 로 문서 행을 접으면 선택이 사라짐") — 행 종류별 식별자 ·
/// 같은 문서가 여러 그룹에 나오므로 문서는 (그룹, 문서) · 항목은 접혀 안 보이면 보이는 가장 가까운 상위(문서 → 그룹)로.
#[derive(Clone, Debug, PartialEq)]
enum SelKey {
    Group(u32),
    Doc(u32, DocKey),
    Item {
        id: u64,
        group: u32,
        doc: Option<DocKey>,
    },
}

#[derive(Clone, Copy, Debug)]
enum RenameKind {
    Item(u64),
    Group(u32),
    /// ★ T-167 B4b: 항목 메모.
    Note(u64),
}

/// ★ T-167 B4b/B4c 드래그(10-31 · 69 §6-5·§6-7): 누른 행 · 누른 점 · 지금 점 · 문턱(4px)을 넘었는가 — 항목 = 다른 그룹으로 이동 ·
/// 그룹 = 순서 바꾸기. 칩(커서 옆 이름)은 `dragchip` 부품(결과 열 머리·탐색기 노드와 같은 모양) · Esc = 취소(C-27).
#[derive(Clone, Copy, Debug)]
struct RowDrag {
    row: usize,
    press: Point,
    cur: Point,
    active: bool,
}

/// 놓을 자리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropTarget {
    /// 항목을 이 그룹으로.
    Group(u32),
    /// 그룹을 이 그룹 앞에(None = 맨 뒤).
    Before(Option<u32>),
}

pub(crate) struct BookmarksPanel {
    visible: bool,
    bounds: Rect,
    scale: f32,
    filter: FilterBar,
    filter_text: String,
    rows: Vec<Row>,
    collapsed_groups: Vec<u32>,
    /// 접은 문서 = (그룹, 문서 **열쇠**) — 이름이 아니라 열쇠라 탭 이름이 바뀌어도 접힘이 유지된다(사용자 09-23).
    collapsed_docs: Vec<(u32, DocKey)>,
    /// 저장소 스냅샷(패널은 저장소를 소유하지 않는다 — `sync`로 받는다).
    items: Vec<Bookmark>,
    groups: Vec<Group>,
    /// ★ 열린 탭의 **지금 이름**(탭 id → 제목 · 호스트가 `set_tab_titles`로 준다). 이름 없는 탭의 북마크(`DocKey::Scratch { tab }`)는
    ///   id로만 묶여 있고 이름은 표시할 때 여기서 찾는다 — 만들 때의 이름(`Script_5`)이 굳어 지금 탭(`NoName1`)과 달라지지 않는다
    ///   (사용자 09-23). 표에 없는 id = 닫힌 탭(`Msg::BmTabGone`).
    tab_titles: Vec<(u64, String)>,
    total_live: usize,
    scroll_y: i32,
    bars: ScrollBars,
    sel: Option<usize>,
    /// 선택 없음일 때의 캐럿 행(빈 곳 클릭 · 테두리만 · 키 이동 시작점 · 사용자 09-23).
    caret: Option<usize>,
    hover: Option<(usize, Instant)>,
    /// 더블클릭 감지(행 · 첫 클릭 시각) · 간격 = `ui.dblclick_ms`(프로젝트 탐색기와 같은 부품 규칙).
    last_click: Option<(usize, Instant)>,
    dblclick_ms: u128,
    list_rect: Rect,
    header_rect: Rect,
    row_h: i32,
    actions: Vec<BmAction>,
    /// 제자리 이름 편집(행 · 상자 · 대상).
    rename: Option<(usize, TextBox, RenameKind)>,
    menu: ContextMenu,
    menu_row: Option<usize>,
    clamp_w: i32,
    focused: bool,
    /// 선택 행의 **이름 글자 시작 x**(마지막 그리기 실측 · 니모닉·줄번호 다음) — 이름 편집 상자를 그 자리에만(사용자 09-23).
    label_x: std::cell::Cell<Option<(usize, i32)>>,
    /// ★ 타입어헤드(사용자 09-28 "북마크 탐색기에도") — nexa-ctl 부품 · 설정 `explorer.typeahead*` 공유.
    typeahead: nexa_ctl::TypeAhead,
    ta_cfg: crate::explorer::TypeAheadCfg,
    now_hint: u64,
    /// ★ T-167 드래그(항목 → 그룹 · 그룹 순서).
    drag: Option<RowDrag>,
}

const ROW_H: f32 = 22.0;
const INPUT_H: f32 = 25.0;
const PAD: f32 = 8.0;
const INDENT: f32 = 14.0;

impl BookmarksPanel {
    /// 언어 전환 뒤 재라벨(사용자 10-13 "플레이스홀더·버튼·토글 다국어").
    pub(crate) fn relabel(&mut self) {
        self.filter.set_placeholder(t(Msg::PhBookmarkFilter));
    }

    pub(crate) fn new() -> Self {
        let filter = FilterBar::new(t(Msg::PhBookmarkFilter), &[]);
        BookmarksPanel {
            visible: false,
            bounds: Rect::default(),
            scale: 1.0,
            filter,
            filter_text: String::new(),
            rows: Vec::new(),
            collapsed_groups: Vec::new(),
            collapsed_docs: Vec::new(),
            items: Vec::new(),
            groups: Vec::new(),
            tab_titles: Vec::new(),
            total_live: 0,
            scroll_y: 0,
            bars: ScrollBars::new(),
            sel: None,
            caret: None,
            hover: None,
            last_click: None,
            dblclick_ms: 400,
            list_rect: Rect::default(),
            header_rect: Rect::default(),
            row_h: 22,
            actions: Vec::new(),
            rename: None,
            menu: ContextMenu::new(),
            menu_row: None,
            clamp_w: i32::MAX / 2,
            focused: false,
            label_x: std::cell::Cell::new(None),
            typeahead: nexa_ctl::TypeAhead::default(),
            ta_cfg: crate::explorer::TypeAheadCfg::default(),
            now_hint: 0,
            drag: None,
        }
    }

    /// 타입어헤드 설정(호스트 · 객체 탐색기와 같은 한 벌).
    pub(crate) fn set_typeahead(&mut self, cfg: crate::explorer::TypeAheadCfg) {
        self.ta_cfg = cfg;
        self.typeahead.set_timeout(cfg.timeout_ms);
        if !cfg.enabled {
            self.typeahead.clear();
        }
    }

    /// 행의 접두 매치용 라벨(그룹 이름 · 문서 이름 · 북마크 표시 이름).
    fn row_label(&self, r: usize) -> String {
        match self.rows.get(r) {
            Some(Row::Group { name, .. }) | Some(Row::Doc { name, .. }) => name.clone(),
            Some(Row::Item { id, .. }) => self.item(*id).map(|b| b.display()).unwrap_or_default(),
            None => String::new(),
        }
    }

    /// 타입어헤드 글자(객체 탐색기와 같은 규칙).
    fn typeahead_char(&mut self, c: char) -> bool {
        if !self.ta_cfg.enabled || !self.ta_cfg.filter.accepts(c) {
            return false;
        }
        let q = self.typeahead.push(c, self.now_hint);
        let n = self.rows.len();
        if n == 0 {
            return true;
        }
        let pos = self.sel.or(self.caret);
        let from = pos.map_or(0, |p| if q.include_caret { p } else { (p + 1) % n });
        if let Some(k) = nexa_ctl::typeahead::find_prefix(n, from, &q.prefix, |k| self.row_label(k))
        {
            self.sel = Some(k);
            self.reveal(k);
        }
        true
    }

    /// 타입어헤드 활성 중의 ↑/↓ = 접두 매치 안에서 순환(처리했으면 true).
    fn ta_step(&mut self, down: bool) -> bool {
        let ta = self.typeahead.composing();
        let n = self.rows.len();
        if ta.is_empty() || n == 0 {
            return false;
        }
        self.typeahead.touch(self.now_hint);
        let pos = self.sel.or(self.caret);
        let from = pos.map_or(0, |p| if down { (p + 1) % n } else { (p + n - 1) % n });
        let hit = if down {
            nexa_ctl::typeahead::find_prefix(n, from, &ta, |k| self.row_label(k))
        } else {
            nexa_ctl::typeahead::find_prefix_rev(n, from, &ta, |k| self.row_label(k))
        };
        if let Some(k) = hit {
            self.sel = Some(k);
            self.reveal(k);
        }
        true
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.visible
    }

    /// 끌어 놓기 대상 = 북마크 필터 상자(10-12 · 보일 때만).
    pub(crate) fn drop_box_at(&self, p: Point) -> Option<Rect> {
        self.visible.then(|| self.filter.drop_box_at(p)).flatten()
    }

    pub(crate) fn drop_insert(&mut self, p: Point, text: &str) -> bool {
        self.visible && self.filter.drop_insert(p, text)
    }

    pub(crate) fn set_visible(&mut self, on: bool) {
        self.visible = on;
        if !on {
            self.rename = None;
            self.menu.close();
        }
    }
    pub(crate) fn bounds(&self) -> Rect {
        if self.visible {
            self.bounds
        } else {
            Rect::default()
        }
    }
    pub(crate) fn set_clamp_width(&mut self, w: i32) {
        self.clamp_w = w;
    }
    pub(crate) fn set_focused(&mut self, on: bool) {
        self.focused = on;
        if !on {
            self.filter.set_focused(false);
            self.rename = None;
        }
    }
    pub(crate) fn focus_filter(&mut self) {
        self.filter.set_focused(true);
    }
    /// 글 입력 상자(필터 · 이름 편집)가 포커스인가 — 호스트의 IME 허용 판정(아니면 패널 = 타입어헤드 대상 · IME 끊음 · 09-28).
    pub(crate) fn wants_ime(&self) -> bool {
        self.rename.is_some() || self.filter.is_focused()
    }

    pub(crate) fn focused_textbox(&mut self) -> Option<&mut TextBox> {
        if let Some((_, tb, _)) = self.rename.as_mut() {
            return Some(tb);
        }
        if self.filter.is_focused() {
            Some(self.filter.tb_mut())
        } else {
            None
        }
    }
    pub(crate) fn take_action(&mut self) -> Option<BmAction> {
        if self.actions.is_empty() {
            None
        } else {
            Some(self.actions.remove(0))
        }
    }
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_open() || self.filter.popup_open()
    }
    /// 열린 우클릭 메뉴 영역(필터 상자 팝업 포함 · 10-13 배타 규칙 전수).
    pub(crate) fn menu_bounds(&self) -> Rect {
        if self.menu.is_open() {
            return self.menu.bounds();
        }
        self.filter.popup_bounds()
    }
    pub(crate) fn close_menu(&mut self) {
        self.menu.close();
        self.filter.close_popups();
    }
    /// 메뉴(팝업 층 · 창의 맨 마지막에).
    pub(crate) fn paint_popup(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        if self.visible {
            self.filter.paint_popup(dc, th);
        }
        if self.visible && self.menu.is_open() {
            self.menu.paint(dc, th);
        }
    }

    /// 선택한 항목/그룹의 이름을 제자리에서 편집(명령 `bookmark.label` · 메뉴) — 상자를 열었으면 true.
    pub(crate) fn begin_rename(&mut self) -> bool {
        let Some(r) = self.sel else { return false };
        let (kind, cur) = match self.rows.get(r) {
            Some(Row::Item { id, .. }) => (
                RenameKind::Item(*id),
                self.item(*id)
                    .and_then(|b| b.label.clone())
                    .unwrap_or_default(),
            ),
            Some(Row::Group { id, name, .. }) => (RenameKind::Group(*id), name.clone()),
            _ => return false,
        };
        self.begin_edit(r, kind, cur)
    }

    /// ★ T-167 B4b 메모(10-31): 선택 항목의 메모를 제자리 상자로(이름 편집과 같은 부품 · Enter = 저장 · 빈 글 = 지움).
    pub(crate) fn begin_note(&mut self) -> bool {
        let Some(r) = self.sel else { return false };
        let Some(Row::Item { id, .. }) = self.rows.get(r).cloned() else {
            return false;
        };
        let cur = self
            .item(id)
            .and_then(|b| b.note.clone())
            .unwrap_or_default();
        self.begin_edit(r, RenameKind::Note(id), cur)
    }

    fn begin_edit(&mut self, r: usize, kind: RenameKind, cur: String) -> bool {
        let mut inv = Invalidations::default();
        let mut tb = TextBox::new("");
        tb.set_scale(self.scale);
        tb.set_text(&cur);
        tb.set_focused(true);
        let y = self.list_rect.y + r as i32 * self.row_h - self.scroll_y;
        // 상자 = 이름 영역에만(니모닉·줄번호 다음 · 마지막 그리기의 실측 x · 없으면 들여쓰기 다음 · 사용자 09-23).
        let x0 = self
            .label_x
            .get()
            .filter(|(row, _)| *row == r)
            .map_or(self.list_rect.x + self.px(INDENT), |(_, x)| x);
        let w = (self.list_rect.right() - self.px(PAD) - x0).max(self.px(40.0));
        tb.set_bounds(Rect::new(x0, y, w, self.row_h), &mut inv);
        tb.on_event(&InputEvent::SelectAll, &mut inv);
        self.rename = Some((r, tb, kind));
        true
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        self.scale = scale;
        let px = |v: f32| (v * scale).round() as i32;
        let pad = px(PAD);
        let ih = px(INPUT_H);
        self.row_h = px(ROW_H);
        self.header_rect = Rect::new(b.x, b.y + px(4.0), b.w, self.row_h);
        let y1 = self.header_rect.bottom() + px(GAP_Y);
        self.filter.set_bounds(
            Rect::new(b.x + pad, y1, (b.w - pad * 2).max(px(80.0)), ih),
            scale,
        );
        let list_top = y1 + ih + px(GAP_Y);
        // 오른쪽 테두리 한 줄(`b.right() - 1`)은 목록 밖 — 머리·선택 행 배경이 스플리터 선을 덮지 않게(사용자 10-13 · 패널 공통).
        self.list_rect = Rect::new(
            b.x,
            list_top,
            (b.w - 1).max(0),
            (b.bottom() - list_top).max(0),
        );
        self.menu.set_scale(scale);
        self.clamp_scroll();
    }

    /// 저장소 스냅샷 → 행.
    pub(crate) fn sync(&mut self, store: &Store) {
        self.items = store.items.clone();
        self.groups = store.groups.clone();
        self.total_live = store.counts().0;
        self.rebuild();
    }

    /// 열린 탭의 지금 이름(탭 id → 제목) — 바뀌었으면 행을 다시 만들고 true(호스트는 탭 제목 세대가 바뀔 때만 부른다).
    pub(crate) fn set_tab_titles(&mut self, titles: Vec<(u64, String)>) -> bool {
        if self.tab_titles == titles {
            return false;
        }
        self.tab_titles = titles;
        self.rebuild();
        true
    }

    /// 문서 행에 보일 이름 — 이름 없는 탭은 **id로 지금 탭 제목**을 찾는다(없으면 닫힌 탭) · 파일·객체는 열쇠의 짧은 이름.
    pub(crate) fn doc_name(&self, key: &DocKey) -> String {
        match key {
            DocKey::Scratch { tab } => self
                .tab_titles
                .iter()
                .find(|(id, _)| id == tab)
                .map_or_else(
                    || tf(Msg::BmTabGone, &[&tab.to_string()]),
                    |(_, t)| t.clone(),
                ),
            other => other.short_name(),
        }
    }

    fn group_label(&self, g: &Group) -> String {
        if g.name.trim().is_empty() {
            t(Msg::BmGroupDefaultName).to_string()
        } else {
            g.name.clone()
        }
    }

    fn rebuild(&mut self) {
        let sel_key = self.sel.and_then(|r| self.sel_key(r));
        let filtering = !self.filter.is_empty();
        let matcher = self.filter.matcher();
        let mut rows: Vec<Row> = Vec::new();
        let groups = self.groups.clone();
        for g in &groups {
            let mut docs: Vec<(DocKey, String, Vec<Bookmark>)> = Vec::new();
            for b in self.items.iter().filter(|b| b.group == g.id) {
                let name = self.doc_name(&b.doc);
                let hay = format!("{} {} {}", b.display(), b.anchor.text, name);
                if filtering && !bookmark_matches(&matcher, &hay, b.anchor.line) {
                    continue;
                }
                match docs.iter_mut().find(|(k, _, _)| *k == b.doc) {
                    Some((_, _, v)) => v.push(b.clone()),
                    None => docs.push((b.doc.clone(), name, vec![b.clone()])),
                }
            }
            docs.sort_by(|x, y| nexa_ctl::natural::cmp_names(&x.1, &y.1));
            let count: usize = docs.iter().map(|d| d.2.len()).sum();
            if count == 0 && filtering {
                continue;
            }
            let g_expanded = filtering || !self.collapsed_groups.contains(&g.id);
            rows.push(Row::Group {
                id: g.id,
                name: self.group_label(g),
                enabled: g.enabled,
                expanded: g_expanded,
                count,
            });
            if !g_expanded {
                continue;
            }
            for (key, name, mut v) in docs {
                v.sort_by_key(|b| b.anchor.line);
                let d_expanded = filtering
                    || !self
                        .collapsed_docs
                        .iter()
                        .any(|(gid, k)| *gid == g.id && *k == key);
                rows.push(Row::Doc {
                    key,
                    name,
                    count: v.len(),
                    expanded: d_expanded,
                    enabled: g.enabled,
                });
                if d_expanded {
                    for b in v {
                        rows.push(Row::Item {
                            id: b.id,
                            enabled: g.enabled,
                        });
                    }
                }
            }
        }
        self.rows = rows;
        self.sel = sel_key.and_then(|k| self.find_sel(&k));
        self.clamp_scroll();
    }

    /// 행 `r`의 선택 열쇠(그룹 · (그룹, 문서) · 항목 + 상위).
    fn sel_key(&self, r: usize) -> Option<SelKey> {
        let group = self.group_of_row(r);
        match self.rows.get(r)? {
            Row::Group { id, .. } => Some(SelKey::Group(*id)),
            Row::Doc { key, .. } => Some(SelKey::Doc(group, key.clone())),
            Row::Item { id, .. } => {
                let doc = (0..r).rev().find_map(|k| match &self.rows[k] {
                    Row::Doc { key, .. } => Some(key.clone()),
                    _ => None,
                });
                Some(SelKey::Item {
                    id: *id,
                    group,
                    doc,
                })
            }
        }
    }

    /// 다시 만든 목록에서 열쇠의 행 — 그 행이 없으면(접혀 숨음) 문서 → 그룹 순으로 보이는 상위 행.
    fn find_sel(&self, k: &SelKey) -> Option<usize> {
        let group_row = |g: u32| {
            self.rows
                .iter()
                .position(|r| matches!(r, Row::Group { id, .. } if *id == g))
        };
        let doc_row = |g: u32, d: &DocKey| {
            (0..self.rows.len()).find(|&i| {
                matches!(&self.rows[i], Row::Doc { key, .. } if key == d)
                    && self.group_of_row(i) == g
            })
        };
        match k {
            SelKey::Group(g) => group_row(*g),
            SelKey::Doc(g, d) => doc_row(*g, d).or_else(|| group_row(*g)),
            SelKey::Item { id, group, doc } => self
                .rows
                .iter()
                .position(|r| matches!(r, Row::Item { id: x, .. } if x == id))
                .or_else(|| doc.as_ref().and_then(|d| doc_row(*group, d)))
                .or_else(|| group_row(*group)),
        }
    }

    fn item(&self, id: u64) -> Option<&Bookmark> {
        self.items.iter().find(|b| b.id == id)
    }

    fn content_h(&self) -> i32 {
        self.rows.len() as i32 * self.row_h
    }

    fn clamp_scroll(&mut self) {
        let max = (self.content_h() - self.list_rect.h).max(0);
        self.scroll_y = self.scroll_y.clamp(0, max);
    }

    fn row_at(&self, p: Point) -> Option<usize> {
        if !self.list_rect.contains(p) {
            return None;
        }
        let r = ((p.y - self.list_rect.y + self.scroll_y) / self.row_h.max(1)) as usize;
        (r < self.rows.len()).then_some(r)
    }

    fn reveal(&mut self, r: usize) {
        let top = r as i32 * self.row_h;
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if top + self.row_h > self.scroll_y + self.list_rect.h {
            self.scroll_y = top + self.row_h - self.list_rect.h;
        }
        self.clamp_scroll();
    }

    /// 접기/펼치기 토글(그룹·문서).
    fn toggle_fold(&mut self, r: usize) {
        match self.rows.get(r).cloned() {
            Some(Row::Group { id, .. }) => {
                if let Some(i) = self.collapsed_groups.iter().position(|g| *g == id) {
                    self.collapsed_groups.remove(i);
                } else {
                    self.collapsed_groups.push(id);
                }
                self.rebuild();
            }
            Some(Row::Doc { key, .. }) => {
                let gid = self.group_of_row(r);
                if let Some(i) = self
                    .collapsed_docs
                    .iter()
                    .position(|(g, k)| *g == gid && *k == key)
                {
                    self.collapsed_docs.remove(i);
                } else {
                    self.collapsed_docs.push((gid, key));
                }
                self.rebuild();
            }
            _ => {}
        }
    }

    fn group_of_row(&self, r: usize) -> u32 {
        (0..=r)
            .rev()
            .find_map(|k| match &self.rows[k] {
                Row::Group { id, .. } => Some(*id),
                _ => None,
            })
            .unwrap_or(nsql_bookmarks::DEFAULT_GROUP)
    }

    /// ★ T-167 드래그 놓을 자리(순수 판정 · 10-31): 항목 = 커서 행이 속한 그룹(목록 아래 빈 곳 = 마지막 그룹) · 그룹 = 커서 행의 그룹 —
    /// 그룹 행 위쪽 절반이면 그 그룹 **앞**, 아니면(아래쪽·문서·항목 행) 다음 그룹 앞(마지막이면 맨 뒤) · 목록 밖 = None.
    fn drop_target(&self, from: usize, p: Point) -> Option<DropTarget> {
        if !self.list_rect.contains(p) {
            return None;
        }
        match self.rows.get(from)? {
            Row::Item { .. } => {
                let r = self.row_at(p).unwrap_or(self.rows.len().saturating_sub(1));
                Some(DropTarget::Group(self.group_of_row(r)))
            }
            Row::Group { .. } => {
                let Some(r) = self.row_at(p) else {
                    return Some(DropTarget::Before(None));
                };
                let gid = self.group_of_row(r);
                let gi = self.groups.iter().position(|g| g.id == gid)?;
                let top = self.list_rect.y + r as i32 * self.row_h - self.scroll_y;
                let upper = matches!(self.rows[r], Row::Group { .. }) && p.y < top + self.row_h / 2;
                Some(DropTarget::Before(if upper {
                    Some(gid)
                } else {
                    self.groups.get(gi + 1).map(|g| g.id)
                }))
            }
            Row::Doc { .. } => None,
        }
    }

    /// 드래그 중인가(호스트 · 시험).
    #[cfg(test)]
    fn dragging(&self) -> bool {
        self.drag.is_some_and(|d| d.active)
    }

    /// 행 활성화 — 항목 = 이동(`permanent` = 정식 탭 · 아니면 미리보기) · 그룹/문서 = 접기 토글.
    fn activate(&mut self, r: usize, permanent: bool) {
        match self.rows.get(r).cloned() {
            Some(Row::Item { id, .. }) => self.actions.push(BmAction::Goto(id, permanent)),
            Some(Row::Group { .. } | Row::Doc { .. }) => self.toggle_fold(r),
            None => {}
        }
    }

    /// 자체 시험(T-154 · 11-02 142차 · S54/S55): 행 번호 또는 라벨 접두(대소문자 무시 · 항목 행 먼저 · 다음 문서/그룹)로 행을 활성화 —
    /// 클릭 경로와 같은 [`Self::activate`](→ `BmAction::Goto`) · `permanent` = 더블클릭(정식 탭) · 아니면 한 번 클릭(미리보기).
    /// 좌표·배율과 무관하게 3-OS 헤드리스에서 같은 길을 지난다. 찾은 행 번호를 돌려준다(없으면 None).
    pub(crate) fn activate_by(&mut self, arg: &str, permanent: bool) -> Option<usize> {
        let r = match arg.parse::<usize>() {
            Ok(r) => (r < self.rows.len()).then_some(r)?,
            Err(_) => {
                let q = arg.to_lowercase();
                let hit = |r: &usize| self.row_label(*r).to_lowercase().starts_with(&q);
                (0..self.rows.len())
                    .filter(|r| matches!(self.rows[*r], Row::Item { .. }))
                    .find(hit)
                    .or_else(|| (0..self.rows.len()).find(hit))?
            }
        };
        self.activate(r, permanent);
        Some(r)
    }

    /// 자체 시험 덤프(142차 · `bm.rows:<파일>`): 보이는 행 목록 — `행\t종류\t라벨` 한 줄씩(그룹 G · 문서 D · 항목 I) · 머리 = `rows=N visible=bool`.
    pub(crate) fn rows_debug(&self) -> String {
        let mut out = format!("rows={} visible={}\n", self.rows.len(), self.visible);
        for r in 0..self.rows.len() {
            let kind = match self.rows[r] {
                Row::Group { .. } => 'G',
                Row::Doc { .. } => 'D',
                Row::Item { .. } => 'I',
            };
            out.push_str(&format!("{r}\t{kind}\t{}\n", self.row_label(r)));
        }
        out
    }

    /// 필터 검색어 이력 잇기(전역 · `filter.bookmarks` · 사용자 09-23).
    pub(crate) fn set_history(&mut self, h: crate::search_history::SharedHistory) {
        self.filter.set_history(h, "filter.bookmarks");
    }

    pub(crate) fn set_dblclick_ms(&mut self, ms: u128) {
        self.dblclick_ms = ms.max(1);
    }

    /// 접은 그룹 id들(프로젝트 파일에 저장 · 사용자 09-23 "좌측 기능별 복원").
    pub(crate) fn collapsed_groups(&self) -> Vec<u32> {
        self.collapsed_groups.clone()
    }

    pub(crate) fn set_collapsed_groups(&mut self, ids: Vec<u32>) {
        if self.collapsed_groups != ids {
            self.collapsed_groups = ids;
            self.rebuild();
        }
    }

    // ───────────── 우클릭 메뉴(69 §6-6) ─────────────

    fn open_menu(&mut self, p: Point) {
        let row = self.row_at(p);
        self.menu_row = row;
        if let Some(r) = row {
            self.sel = Some(r);
        }
        let mut items: Vec<CtxItem> = Vec::new();
        match row.and_then(|r| self.rows.get(r).cloned()) {
            Some(Row::Item { id, .. }) => {
                let bm = self.item(id).cloned();
                items.push(CtxItem::item("open", t(Msg::MnBmOpen)));
                items.push(CtxItem::Separator);
                items.push(CtxItem::item("rename", t(Msg::MnBmLabel)));
                items.push(CtxItem::item("note", t(Msg::MnBmNote)));
                // 같은 문서의 다른 북마크가 쓰는 번호 = "사용 중: N줄" 보조 글(사용자 10-22 · 고르면 호스트가 가져오기 확인).
                let used: Vec<(u8, u32)> = bm
                    .as_ref()
                    .map(|cur| {
                        self.items
                            .iter()
                            .filter(|b| b.doc == cur.doc && b.is_live())
                            .filter_map(|b| b.mnemonic.map(|m| (m, b.anchor.line)))
                            .collect()
                    })
                    .unwrap_or_default();
                let mn: Vec<CtxItem> = (0..10u8)
                    .map(|n| {
                        // 사용 중(자기 것 포함) = ✓ + 줄 번호만(사용자 10-22).
                        let line = used.iter().find(|(m, _)| *m == n).map(|(_, l)| *l);
                        CtxItem::item(format!("mn:{n}"), n.to_string())
                            .with_checked(line.is_some())
                            .with_sub(line.map_or(String::new(), |l| {
                                format!("  {}", tf(Msg::MnBmMnemonicInUse, &[&(l + 1).to_string()]))
                            }))
                    })
                    .collect();
                items.push(CtxItem::submenu("mn", t(Msg::MnBmMnemonic), mn));
                // ★ "니모닉 지우기" = "니모닉 ▸" 바로 밑 최상위 항목(사용자 10-22 · 거터 메뉴와 같은 배치).
                items.push(CtxItem::maybe(
                    "mn:clear",
                    t(Msg::MnBmMnemonicClear),
                    bm.as_ref().is_some_and(|b| b.mnemonic.is_some()),
                ));
                let cur_g = bm.as_ref().map_or(0, |b| b.group);
                let mut gs: Vec<CtxItem> = self
                    .groups
                    .iter()
                    .map(|g| {
                        CtxItem::maybe(format!("grp:{}", g.id), self.group_label(g), g.id != cur_g)
                    })
                    .collect();
                gs.push(CtxItem::Separator);
                gs.push(CtxItem::item("new_group", t(Msg::MnBmNewGroup)));
                items.push(CtxItem::submenu("grp", t(Msg::MnBmMoveGroup), gs));
                items.push(CtxItem::Separator);
                items.push(CtxItem::item("remove", t(Msg::MnBmRemove)));
            }
            Some(Row::Doc { .. }) => {
                items.push(CtxItem::item("doc.open", t(Msg::MnBmDocOpen)));
                items.push(CtxItem::Separator);
                items.push(CtxItem::item("doc.select", t(Msg::MnBmDocSelectAll)));
                items.push(CtxItem::Separator);
                items.push(CtxItem::item("doc.remove", t(Msg::MnBmDocRemoveAll)));
            }
            Some(Row::Group { id, enabled, .. }) => {
                let is_default = self
                    .groups
                    .iter()
                    .find(|g| g.id == id)
                    .is_some_and(|g| g.default);
                items.push(CtxItem::item("grp.rename", t(Msg::MnBmGroupRename)));
                items.push(CtxItem::maybe(
                    "grp.default",
                    t(Msg::MnBmGroupDefault),
                    !is_default,
                ));
                items.push(CtxItem::item(
                    "grp.toggle",
                    if enabled {
                        t(Msg::MnBmGroupDisable)
                    } else {
                        t(Msg::MnBmGroupEnable)
                    },
                ));
                items.push(CtxItem::Separator);
                items.push(CtxItem::item("new_group", t(Msg::MnBmNewGroup)));
                items.push(CtxItem::Separator);
                items.push(CtxItem::maybe(
                    "grp.delete",
                    t(Msg::MnBmGroupDelete),
                    !is_default,
                ));
                items.push(CtxItem::maybe(
                    "grp.delete_all",
                    t(Msg::MnBmGroupDeleteAll),
                    !is_default,
                ));
            }
            None => {
                items.push(CtxItem::item("new_group", t(Msg::MnBmNewGroup)));
                items.push(CtxItem::item("remove_invalid", t(Msg::MnBmRemoveInvalid)));
                items.push(CtxItem::Separator);
                items.push(CtxItem::item("settings", t(Msg::MnBmSettings)));
            }
        }
        let text_w = (self.row_h * 10).max(180);
        // host = 아는 한 창 전체(팝업 배치 규칙 ③) — 패널은 창 높이를 모르므로 폭만 clamp · 세로는 그리는 시점의 표면 안전망에 기댄다.
        let host = Rect::new(0, 0, self.clamp_w, i32::MAX / 4);
        crate::menu_icons::open_at(&mut self.menu, p.x, p.y, items, host, text_w, self.scale);
    }

    fn menu_pick(&mut self, id: &str) {
        let row = self.menu_row.and_then(|r| self.rows.get(r).cloned());
        let item_id = match &row {
            Some(Row::Item { id, .. }) => Some(*id),
            _ => None,
        };
        match id {
            "open" => {
                if let Some(i) = item_id {
                    self.actions.push(BmAction::Goto(i, true));
                }
            }
            "rename" | "grp.rename" => {
                if let Some(r) = self.menu_row {
                    self.sel = Some(r);
                    self.begin_rename();
                }
            }
            "note" => {
                if let Some(r) = self.menu_row {
                    self.sel = Some(r);
                    self.begin_note();
                }
            }
            "mn:clear" => {
                if let Some(i) = item_id {
                    self.actions.push(BmAction::Mnemonic(i, None));
                }
            }
            "remove" => {
                if let Some(i) = item_id {
                    self.actions.push(BmAction::Remove(i));
                }
            }
            "doc.open" | "doc.select" | "doc.remove" => {
                if let Some(Row::Doc { key, .. }) = row {
                    let act = match id {
                        "doc.open" => match self.items.iter().find(|b| b.doc == key) {
                            Some(b) => BmAction::Goto(b.id, true),
                            None => return,
                        },
                        "doc.select" => BmAction::SelectAllInDoc(key),
                        _ => BmAction::RemoveDoc(key),
                    };
                    self.actions.push(act);
                }
            }
            "grp.default" | "grp.toggle" | "grp.delete" | "grp.delete_all" => {
                if let Some(Row::Group { id: gid, .. }) = row {
                    self.actions.push(match id {
                        "grp.default" => BmAction::DefaultGroup(gid),
                        "grp.toggle" => BmAction::ToggleGroup(gid),
                        "grp.delete" => BmAction::DeleteGroup(gid, true),
                        _ => BmAction::DeleteGroup(gid, false),
                    });
                }
            }
            "new_group" => self.actions.push(BmAction::NewGroup),
            "remove_invalid" => self.actions.push(BmAction::RemoveInvalid),
            "settings" => self.actions.push(BmAction::OpenSettings),
            other => {
                if let Some(n) = other.strip_prefix("mn:").and_then(|n| n.parse::<u8>().ok()) {
                    if let Some(i) = item_id {
                        self.actions.push(BmAction::Mnemonic(i, Some(n)));
                    }
                } else if let Some(g) = other
                    .strip_prefix("grp:")
                    .and_then(|g| g.parse::<u32>().ok())
                {
                    if let Some(i) = item_id {
                        self.actions.push(BmAction::MoveGroup(i, g));
                    }
                }
            }
        }
    }

    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        if !self.visible {
            return false;
        }
        self.now_hint = now_ms;
        let mut r = self.filter.tick(now_ms) | self.bars.tick(now_ms) | self.typeahead.tick(now_ms);
        if let Some((_, tb, _)) = self.rename.as_mut() {
            r |= tb.tick(now_ms);
        }
        r
    }

    pub(crate) fn animating(&self) -> bool {
        self.visible && self.filter.is_animating()
    }

    /// 이벤트(마우스 = 패널 안 · 키 = 포커스일 때 · 메뉴가 열려 있으면 메뉴가 먼저) — 다시 그려야 하면 true.
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        if !self.visible {
            return false;
        }
        let mut inv = Invalidations::default();
        // ★ 필터 팝업(이력 드롭다운) 열림 중 마우스는 틀이 먼저(사용자 10-07 · 공용 규칙 `popup_takes/keeps`).
        // ★ 상자 팝업(편집 메뉴·이력)이 떠 있으면 키는 **그 상자(메뉴)가 먼저**(팝업 최상위 · 사용자 10-13 "모든 패널에서 다른 컨트롤이 먼저 수신").
        if self.filter.popup_open()
            && matches!(ev, InputEvent::Key { .. } | InputEvent::Char { .. })
        {
            let was = self.filter.history_open();
            let fe = self.filter.on_event(ev, &mut inv);
            match fe {
                FilterEvent::Changed => {
                    self.filter_text = self.filter.text();
                    self.rebuild();
                }
                // 이력 목록의 마지막 항목에서 ↓ · Tab = 목록을 닫고 북마크 행으로(종전엔 닫히기만 했다 · T-209).
                FilterEvent::LeaveDown => self.leave_filter_down(),
                _ => {}
            }
            // 이력 목록이 닫히기만 한 Enter 는 아래 Enter 가지(열기)로 잇는다(T-209).
            if !self.filter.enter_falls_through(was, ev, fe) {
                return true;
            }
        }
        if self.filter.popup_takes(ev) {
            if self.filter_feed(ev) == FilterEvent::LeaveDown {
                self.leave_filter_down();
            }
            if self.filter.popup_keeps(ev) {
                return true;
            }
        }
        if matches!(
            ev,
            InputEvent::MouseMove { .. } | InputEvent::MouseUp { .. }
        ) && self.filter.on_event(ev, &mut inv) == FilterEvent::Changed
        {
            self.filter_text = self.filter.text();
            self.rebuild();
            return true;
        }
        if self.menu.is_open() {
            let outside = self.menu.is_outside_click(ev);
            let consumed = self.menu.on_event(ev) && !outside;
            if let Some(id) = self.menu.take_picked() {
                self.menu_pick(&id);
                return true;
            }
            if consumed {
                return true;
            }
            if matches!(ev, InputEvent::MouseMove { .. }) {
                return false;
            }
        }
        if let Some((_, tb, kind)) = self.rename.as_mut() {
            match ev {
                InputEvent::Key {
                    key: CtlKey::Enter, ..
                } => {
                    let text = tb.text();
                    let act = match kind {
                        RenameKind::Item(id) => BmAction::Rename(*id, text),
                        RenameKind::Group(g) => BmAction::RenameGroup(*g, text),
                        RenameKind::Note(id) => BmAction::Note(*id, text),
                    };
                    self.actions.push(act);
                    self.rename = None;
                    return true;
                }
                InputEvent::Key {
                    key: CtlKey::Escape,
                    ..
                } => {
                    self.rename = None;
                    return true;
                }
                InputEvent::MouseDown { x, y, .. }
                    if !tb.bounds().contains(Point { x: *x, y: *y }) =>
                {
                    self.rename = None;
                }
                _ => {
                    tb.on_event(ev, &mut inv);
                    return true;
                }
            }
        }
        let (_, ny, consumed) = self.bars.on_event(
            ev,
            self.list_rect,
            self.list_rect.w,
            self.content_h().max(self.list_rect.h),
            0,
            self.scroll_y,
            self.scale,
        );
        if ny != self.scroll_y {
            self.scroll_y = ny;
            self.clamp_scroll();
        }
        if consumed {
            return true;
        }
        match *ev {
            InputEvent::MouseMove { x, y } => {
                let p = Point { x, y };
                // ★ T-167 드래그: 문턱(4px)을 넘으면 끌기 시작(더블클릭 판정은 버림) · 끄는 동안은 칩·놓을 자리만 갱신.
                let th = self.px(4.0);
                if let Some(d) = self.drag.as_mut() {
                    d.cur = p;
                    if !d.active && ((p.x - d.press.x).abs() >= th || (p.y - d.press.y).abs() >= th)
                    {
                        d.active = true;
                        self.last_click = None;
                    }
                    if d.active {
                        return true;
                    }
                }
                let h = self.row_at(p);
                let changed = h != self.hover.map(|(r, _)| r);
                self.hover = h.map(|r| (r, Instant::now()));
                changed
            }
            InputEvent::MouseUp { x, y } => {
                let Some(d) = self.drag.take() else {
                    return false;
                };
                if !d.active {
                    return false;
                }
                let p = Point { x, y };
                if let Some(t) = self.drop_target(d.row, p) {
                    match (self.rows.get(d.row).cloned(), t) {
                        (Some(Row::Item { id, .. }), DropTarget::Group(g)) => {
                            if self.item(id).is_some_and(|b| b.group != g) {
                                self.actions.push(BmAction::MoveGroup(id, g));
                            }
                        }
                        (Some(Row::Group { id, .. }), DropTarget::Before(before))
                            if before != Some(id) =>
                        {
                            self.actions.push(BmAction::ReorderGroup(id, before));
                        }
                        _ => {}
                    }
                }
                true
            }
            InputEvent::RightDown { x, y } => {
                let p = Point { x, y };
                if self.filter.bounds().contains(p) {
                    // 필터 상자 우클릭 = 편집 메뉴(틀이 연다 · 10-13).
                    self.filter.set_focused(true);
                    let _ = self.filter.on_event(ev, &mut inv);
                    return true;
                }
                self.filter.set_focused(false);
                self.open_menu(p);
                true
            }
            InputEvent::MouseDown { x, y, .. } => {
                let p = Point { x, y };
                let in_f = self.filter.bounds().contains(p);
                self.filter.set_focused(in_f);
                if in_f {
                    if self.filter.on_event(ev, &mut inv) == FilterEvent::Changed {
                        self.filter_text = self.filter.text();
                        self.rebuild();
                    }
                    return true;
                }
                if let Some(r) = self.row_at(p) {
                    self.sel = Some(r);
                    // ★ T-167 드래그 후보(항목·그룹 행) — 문턱을 넘기 전에는 평소 클릭과 같다.
                    self.drag =
                        matches!(self.rows.get(r), Some(Row::Item { .. } | Row::Group { .. }))
                            .then_some(RowDrag {
                                row: r,
                                press: p,
                                cur: p,
                                active: false,
                            });
                    // 같은 행을 `dblclick_ms` 안에 다시 = 더블클릭 → 정식 탭(프로젝트 탐색기와 같은 규칙 · 사용자 09-23) · 세 번째는 새 시작.
                    let now = Instant::now();
                    let dbl = matches!(self.last_click, Some((j, t0)) if j == r && now.duration_since(t0).as_millis() < self.dblclick_ms);
                    self.last_click = if dbl { None } else { Some((r, now)) };
                    match self.rows.get(r) {
                        Some(Row::Item { .. }) => self.activate(r, dbl),
                        _ => {
                            // 셰브론 자리(왼쪽)를 누르면 접기 · 그 밖은 선택만.
                            if x < self.list_rect.x + self.px(22.0) + self.row_indent(r) {
                                self.toggle_fold(r);
                            }
                        }
                    }
                } else if self.list_rect.contains(p) {
                    // 빈 곳 클릭 = 선택 해제 · 캐럿(테두리)만 남김(사용자 09-23).
                    self.caret = self.sel.or(self.caret);
                    self.sel = None;
                }
                true
            }
            InputEvent::Wheel { delta } => {
                self.scroll_y -= delta / 120 * self.row_h * 3;
                self.clamp_scroll();
                true
            }
            InputEvent::Char { .. }
            | InputEvent::SelectAll
            | InputEvent::Undo
            | InputEvent::Redo
                if self.filter.is_focused() =>
            {
                // 🔧 글자 사건이 필터에 닿지 않던 결함(사용자 09-23 "필터에 입력이 되지 않아") — 키 사건과 같은 길.
                self.filter_feed(ev);
                true
            }
            // ★ 글자 = 타입어헤드(필터 포커스가 아닐 때 · 사용자 09-28) · Backspace = 접두 한 글자 지우기.
            InputEvent::Char { c, .. } => {
                if c == '\u{8}' {
                    if self.typeahead.is_active() {
                        if let Some(q) = self.typeahead.backspace(self.now_hint) {
                            let n = self.rows.len();
                            let from = self.sel.or(self.caret).unwrap_or(0);
                            if let Some(k) =
                                nexa_ctl::typeahead::find_prefix(n, from, &q.prefix, |k| {
                                    self.row_label(k)
                                })
                            {
                                self.sel = Some(k);
                                self.reveal(k);
                            }
                        }
                        return true;
                    }
                    return false;
                }
                if c == '\t' || c == '\n' || c == '\r' {
                    return false;
                }
                self.typeahead_char(c)
            }
            InputEvent::Key { key, primary, .. } => {
                // ★ T-167 드래그 중 Esc = 취소(칩을 걷고 아무것도 바꾸지 않는다 · C-27).
                if key == CtlKey::Escape && self.drag.is_some_and(|d| d.active) {
                    self.drag = None;
                    return true;
                }
                if self.filter.is_focused() {
                    match key {
                        // ↑/↓/PgUp/PgDn/Home/End = 이력(드롭다운/Flat)이 먼저 · 끝에서 ↓ = 목록으로(사용자 09-23) ·
                        //   이력이 손대지 않으면(None) 종전대로 목록 이동.
                        CtlKey::Down
                        | CtlKey::Up
                        | CtlKey::Home
                        | CtlKey::End
                        | CtlKey::PageUp
                        | CtlKey::PageDown => match self.filter_feed(ev) {
                            FilterEvent::Consumed | FilterEvent::Changed => return true,
                            FilterEvent::LeaveDown => {
                                self.leave_filter_down();
                                return true;
                            }
                            _ => {}
                        },
                        // Enter(열기)는 패널이 가로채 상자에 닿지 않는다 — 검색어를 여기서 이력에 올린다(T-209).
                        CtlKey::Enter if !self.rows.is_empty() => self.filter.history_commit(),
                        CtlKey::Delete if !self.rows.is_empty() => {}
                        CtlKey::Escape => {
                            if self.filter_text.is_empty() {
                                return false;
                            }
                            self.filter.set_text("");
                            self.filter_text.clear();
                            self.rebuild();
                            return true;
                        }
                        _ => {
                            if self.filter_feed(ev) == FilterEvent::LeaveDown {
                                self.leave_filter_down();
                            }
                            return true;
                        }
                    }
                }
                let n = self.rows.len();
                if matches!(key, CtlKey::Down | CtlKey::Up) && self.ta_step(key == CtlKey::Down) {
                    return true;
                }
                if matches!(key, CtlKey::Escape) && self.typeahead.is_active() {
                    self.typeahead.clear();
                    return true;
                }
                match key {
                    CtlKey::Down if n > 0 => {
                        let r = self.sel.or(self.caret).map_or(0, |s| (s + 1).min(n - 1));
                        self.sel = Some(r);
                        self.reveal(r);
                        true
                    }
                    CtlKey::Up if n > 0 => {
                        let r = self.sel.or(self.caret).map_or(0, |s| s.saturating_sub(1));
                        self.sel = Some(r);
                        self.reveal(r);
                        true
                    }
                    CtlKey::Home if n > 0 => {
                        self.sel = Some(0);
                        self.reveal(0);
                        true
                    }
                    CtlKey::End if n > 0 => {
                        self.sel = Some(n - 1);
                        self.reveal(n - 1);
                        true
                    }
                    CtlKey::Enter => {
                        if let Some(r) = self.sel {
                            if primary {
                                if let Some(Row::Item { id, .. }) = self.rows.get(r) {
                                    if let Some(b) = self.item(*id) {
                                        self.actions.push(BmAction::SelectAllInDoc(b.doc.clone()));
                                    }
                                }
                            } else {
                                // Enter = 정식 탭(프로젝트 탐색기 Enter와 같음).
                                self.activate(r, true);
                            }
                        }
                        true
                    }
                    CtlKey::Delete => {
                        match self.sel.and_then(|r| self.rows.get(r).cloned()) {
                            Some(Row::Item { id, .. }) => self.actions.push(BmAction::Remove(id)),
                            Some(Row::Doc { key, .. }) => {
                                self.actions.push(BmAction::RemoveDoc(key))
                            }
                            _ => {}
                        }
                        true
                    }
                    CtlKey::Space => {
                        if let Some(r) = self.sel {
                            match self.rows.get(r) {
                                Some(Row::Group { id, .. }) => {
                                    self.actions.push(BmAction::ToggleGroup(*id));
                                }
                                Some(Row::Doc { .. }) => self.toggle_fold(r),
                                _ => {}
                            }
                        }
                        true
                    }
                    CtlKey::Left => {
                        if let Some(r) = self.sel {
                            match self.rows.get(r) {
                                Some(Row::Item { .. }) => {
                                    if let Some(d) = (0..r)
                                        .rev()
                                        .find(|&k| matches!(self.rows[k], Row::Doc { .. }))
                                    {
                                        self.sel = Some(d);
                                        self.reveal(d);
                                    }
                                }
                                Some(Row::Doc { expanded: true, .. })
                                | Some(Row::Group { expanded: true, .. }) => self.toggle_fold(r),
                                Some(Row::Doc { .. }) => {
                                    if let Some(g) = (0..r)
                                        .rev()
                                        .find(|&k| matches!(self.rows[k], Row::Group { .. }))
                                    {
                                        self.sel = Some(g);
                                        self.reveal(g);
                                    }
                                }
                                _ => {}
                            }
                        }
                        true
                    }
                    CtlKey::Right => {
                        if let Some(r) = self.sel {
                            if let Some(
                                Row::Doc {
                                    expanded: false, ..
                                }
                                | Row::Group {
                                    expanded: false, ..
                                },
                            ) = self.rows.get(r)
                            {
                                self.toggle_fold(r);
                            }
                        }
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// 필터 상자에 사건을 넣고 표시 글(조합 중 글자 포함)이 바뀌었으면 다시 거른다.
    fn filter_feed(&mut self, ev: &InputEvent) -> FilterEvent {
        let mut inv = Invalidations::default();
        let evt = self.filter.on_event(ev, &mut inv);
        let now = self.filter.display_text();
        if evt == FilterEvent::Changed || now != self.filter_text {
            self.filter_text = now;
            self.rebuild();
        }
        evt
    }

    /// 필터에 포커스인 채 이력 끝에서 ↓/Tab — 목록 첫 행으로 포커스(사용자 09-23).
    fn leave_filter_down(&mut self) {
        self.filter.set_focused(false);
        if !self.rows.is_empty() {
            self.sel = Some(0);
            self.reveal(0);
        }
    }

    /// IME 조합·확정 뒤 호스트가 부른다 — 조합 중 글자까지 바로 거른다(확장 패널과 같은 규칙 · 사용자 09-23).
    pub(crate) fn query_changed(&mut self) {
        if !self.filter.is_focused() {
            return;
        }
        self.filter.refresh();
        let now = self.filter.display_text();
        if now != self.filter_text {
            self.filter_text = now;
            self.rebuild();
        }
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn row_indent(&self, r: usize) -> i32 {
        match self.rows.get(r) {
            Some(Row::Group { .. }) => 0,
            Some(Row::Doc { .. }) => self.px(INDENT),
            Some(Row::Item { .. }) => self.px(INDENT) * 2,
            None => 0,
        }
    }

    pub(crate) fn paint(&mut self, dc: &mut dyn DrawCtx, th: &Theme) {
        if !self.visible {
            return;
        }
        let px = |v: f32| (v * self.scale).round() as i32;
        let b = self.bounds;
        let pad = px(PAD);
        dc.fill_rect(b, th.panel_bg);
        dc.fill_rect(Rect::new(b.right() - 1, b.y, 1, b.h), th.border);
        dc.select_font(FontSlot::Base, true);
        let hr = self.header_rect;
        let hy = dc.text_center_y(hr.y, hr.h);
        let title = tf(Msg::BmPanelTitle, &[&self.total_live.to_string()]);
        dc.text(hr.x + pad, hy, hr, &title, th.text);
        dc.select_font(FontSlot::Base, false);
        self.filter.paint(dc, th, true);
        let lr = self.list_rect;
        let rh = self.row_h.max(1);
        if self.rows.is_empty() {
            dc.select_font(FontSlot::Status, false);
            let mut y = lr.y + px(6.0);
            let msg = if self.filter_text.trim().is_empty() {
                t(Msg::BmEmptyHint)
            } else {
                t(Msg::BmNoMatch)
            };
            for line in msg.split('\n') {
                let ty = dc.text_center_y(y, rh);
                dc.text(
                    lr.x + pad,
                    ty,
                    Rect::new(lr.x, y, lr.w, rh),
                    line,
                    th.text_dim,
                );
                y += rh;
            }
            dc.select_font(FontSlot::Base, false);
            return;
        }
        let first = (self.scroll_y / rh) as usize;
        let mut y = lr.y - self.scroll_y % rh;
        let hover_row = self.hover.map(|(r, _)| r);
        // 셰브론 = 객체/프로젝트 탐색기와 같은 부품(`draw_chevron_90_in` · 글꼴 높이 · 접힘 흐림 · 펼침/호버 본문색 · 사용자 09-22).
        let chev_w = dc.text_height().max(10);
        for r in first..self.rows.len() {
            if y >= lr.bottom() {
                break;
            }
            let row_rect = Rect::new(lr.x, y, lr.w, rh);
            if self.sel == Some(r) {
                dc.fill_rect(
                    row_rect,
                    if self.focused {
                        th.sel_bg
                    } else {
                        th.sel_bg_inactive
                    },
                );
            } else if self.sel.is_none() && self.caret == Some(r) {
                dc.stroke_round_rect(row_rect, 0, th.text_dim, 1.0);
            } else if hover_row == Some(r) {
                dc.fill_rect_alpha(row_rect, th.text, 0.06);
            }
            // 이름 편집 중인 행 = 니모닉·줄번호(또는 셰브론·■)는 그대로 그리고 **이름 자리에만** 상자(사용자 09-23).
            let renaming = self.rename.as_ref().is_some_and(|(rr, _, _)| *rr == r);
            let ty = dc.text_center_y(y, rh);
            let indent = self.row_indent(r);
            match &self.rows[r] {
                Row::Group {
                    name,
                    enabled,
                    expanded,
                    count,
                    ..
                } => {
                    let color = if *expanded || hover_row == Some(r) {
                        th.text
                    } else {
                        th.text_dim
                    };
                    nexa_ctl::controls::draw_chevron_90_in(
                        dc,
                        Rect::new(lr.x + pad, y + (rh - chev_w) / 2, chev_w, chev_w),
                        color,
                        *expanded,
                        Some(row_rect),
                    );
                    let tx = lr.x + pad + chev_w + px(4.0);
                    let sw = dc.text_width("■");
                    dc.text(
                        tx,
                        ty,
                        row_rect,
                        if *enabled { "■" } else { "□" },
                        if *enabled { th.accent } else { th.text_dim },
                    );
                    let tx = tx + sw + px(6.0);
                    if self.sel == Some(r) {
                        self.label_x.set(Some((r, tx)));
                    }
                    if renaming {
                        if let Some((_, tb, _)) = &self.rename {
                            tb.paint(dc, th);
                        }
                        y += rh;
                        continue;
                    }
                    dc.select_font(FontSlot::Base, true);
                    let cnt = count.to_string();
                    let cw = dc.text_width(&cnt);
                    let clip = Rect::new(tx, y, (lr.right() - tx - cw - pad * 2).max(0), rh);
                    dc.text(
                        tx,
                        ty,
                        clip,
                        name,
                        if *enabled { th.text } else { th.text_dim },
                    );
                    dc.select_font(FontSlot::Base, false);
                    dc.text(lr.right() - pad - cw, ty, row_rect, &cnt, th.text_dim);
                }
                Row::Doc {
                    name,
                    count,
                    expanded,
                    enabled,
                    ..
                } => {
                    let color = if *expanded || hover_row == Some(r) {
                        th.text
                    } else {
                        th.text_dim
                    };
                    nexa_ctl::controls::draw_chevron_90_in(
                        dc,
                        Rect::new(lr.x + pad + indent, y + (rh - chev_w) / 2, chev_w, chev_w),
                        color,
                        *expanded,
                        Some(row_rect),
                    );
                    let tx = lr.x + pad + indent + chev_w + px(4.0);
                    let cnt = count.to_string();
                    let cw = dc.text_width(&cnt);
                    let clip = Rect::new(tx, y, (lr.right() - tx - cw - pad * 2).max(0), rh);
                    dc.text(
                        tx,
                        ty,
                        clip,
                        name,
                        if *enabled { th.text } else { th.text_dim },
                    );
                    dc.text(lr.right() - pad - cw, ty, row_rect, &cnt, th.text_dim);
                }
                Row::Item { id, enabled } => {
                    let Some(bm) = self.item(*id) else {
                        y += rh;
                        continue;
                    };
                    let live = bm.is_live() && *enabled;
                    let fg = if live { th.text } else { th.text_dim };
                    let mut tx = lr.x + pad + indent;
                    let badge = match bm.mnemonic {
                        Some(n) => format!("{n}"),
                        None => "▮".into(),
                    };
                    let bw = dc.text_width(&badge);
                    dc.text(
                        tx,
                        ty,
                        row_rect,
                        &badge,
                        if live { th.accent } else { th.text_dim },
                    );
                    tx += bw.max(px(12.0)) + px(6.0);
                    dc.select_font(FontSlot::Status, false);
                    let ln = (bm.anchor.line + 1).to_string();
                    let lw = dc.text_width(&ln);
                    dc.text(tx, ty, row_rect, &ln, th.text_dim);
                    dc.select_font(FontSlot::Base, false);
                    tx += lw + px(8.0);
                    if self.sel == Some(r) {
                        self.label_x.set(Some((r, tx)));
                    }
                    if renaming {
                        if let Some((_, tb, _)) = &self.rename {
                            tb.paint(dc, th);
                        }
                        y += rh;
                        continue;
                    }
                    let clip = Rect::new(tx, y, (lr.right() - tx - pad).max(0), rh);
                    let named = bm.label.as_deref().map(str::trim).filter(|l| !l.is_empty());
                    if let (Some(label), false) = (named, matches!(bm.state, State::Invalid { .. }))
                    {
                        // ★ 이름 있는 북마크 = 이름을 강조색·굵게, 줄 본문은 흐리게 — 이름 없는 것(본문만 · 본문색)과
                        //   한눈에 구분(사용자 09-23 "named와 unnamed를 식별").
                        dc.select_font(FontSlot::Base, true);
                        let shown = nexa_ctl::draw::ellipsize_middle(dc, label, clip.w);
                        let lw = dc.text_width(&shown);
                        dc.text(
                            tx,
                            ty,
                            clip,
                            &shown,
                            if live { th.accent } else { th.text_dim },
                        );
                        dc.select_font(FontSlot::Base, false);
                        let sx = tx + lw + px(8.0);
                        let snippet = bm.anchor.text.trim();
                        if !snippet.is_empty() && sx < clip.right() {
                            let sc = Rect::new(sx, y, clip.right() - sx, rh);
                            let s2 = nexa_ctl::draw::ellipsize_middle(dc, snippet, sc.w);
                            dc.text(sx, ty, sc, &s2, th.text_dim);
                        }
                        y += rh;
                        continue;
                    }
                    let mut text = bm.display();
                    // ★ B4b 메모 = 이름 뒤 ` — 메모`(한 줄 · 줄바꿈은 공백으로).
                    if let Some(n) = bm.note.as_deref().filter(|n| !n.trim().is_empty()) {
                        text = format!("{text}  — {}", n.replace(['\n', '\r'], " "));
                    }
                    // ★ B5 복사본 = 출처 칩 ` ⟵ HR.PKG_X`(69 §2-4 · D-167).
                    if let Some(o) = &bm.origin {
                        text = format!("{text}  ⟵ {}", o.short_name());
                    }
                    if let State::Invalid { reason, .. } = bm.state {
                        let why = match reason {
                            Reason::FileMissing => t(Msg::BmReasonFile),
                            Reason::ObjectMissing => t(Msg::BmReasonObject),
                            Reason::TextGone => t(Msg::BmReasonText),
                            Reason::ServerUnknown => t(Msg::BmReasonServer),
                            Reason::TooBig => t(Msg::BmReasonBig),
                        };
                        text = format!("{text}  · {why}");
                    }
                    let shown = nexa_ctl::draw::ellipsize_middle(dc, &text, clip.w);
                    dc.text(tx, ty, clip, &shown, fg);
                }
            }
            y += rh;
        }
        // ★ T-167 드래그: 놓을 자리(항목 = 대상 그룹 행 강조 · 그룹 = 끼울 자리 선) + 커서 옆 칩(`dragchip` 부품 · C-27).
        if let Some(d) = self.drag.filter(|d| d.active) {
            let group_row_y = |g: u32| -> Option<i32> {
                self.rows
                    .iter()
                    .position(|r| matches!(r, Row::Group { id, .. } if *id == g))
                    .map(|gr| lr.y + gr as i32 * rh - self.scroll_y)
            };
            match self.drop_target(d.row, d.cur) {
                Some(DropTarget::Group(g)) => {
                    if let Some(y) = group_row_y(g).filter(|y| *y >= lr.y && *y < lr.bottom()) {
                        dc.fill_rect_alpha(Rect::new(lr.x, y, lr.w, rh), th.accent, 0.14);
                    }
                }
                Some(DropTarget::Before(b)) => {
                    let y = match b {
                        Some(g) => group_row_y(g),
                        None => Some(lr.y + self.rows.len() as i32 * rh - self.scroll_y),
                    };
                    if let Some(y) = y.filter(|y| *y >= lr.y && *y <= lr.bottom()) {
                        dc.fill_rect(Rect::new(lr.x, (y - 1).max(lr.y), lr.w, 2), th.accent);
                    }
                }
                None => {}
            }
            let name = match self.rows.get(d.row) {
                Some(Row::Item { id, .. }) => {
                    self.item(*id).map(Bookmark::display).unwrap_or_default()
                }
                Some(Row::Group { name, .. }) => name.clone(),
                _ => String::new(),
            };
            if !name.is_empty() {
                crate::dragchip::paint(dc, th, self.scale, &name, d.cur);
            }
        }
        // 타입어헤드 HUD(입력 중 접두 · 패널 영역 기준 3×3 위치 · 객체 탐색기와 같은 부품).
        let ta_text = self.typeahead.composing();
        if !ta_text.is_empty() {
            nexa_ctl::typeahead::paint_hud(
                dc,
                self.bounds,
                self.scale,
                self.ta_cfg.pos,
                &ta_text,
                th,
            );
        }
        self.bars.paint(
            dc,
            th,
            lr,
            lr.w,
            self.content_h().max(lr.h),
            0,
            self.scroll_y,
            self.scale,
        );
    }
}

/// 필터 판정(T-263 · docs/98 §6): 낱말·정규식은 종전대로 글에 · 구조 질의는 `line:`(화면에 보이는 1부터 세는 줄 · 숫자 비교)을 본다.
fn bookmark_matches(m: &crate::filterbar::Matcher, hay: &str, line0: u32) -> bool {
    let fields = [("line", (line0 + 1).to_string())];
    m.matches_facts(&crate::filterbar::NodeFacts {
        text: hay,
        kind: Some("bookmark"),
        size: None,
        fields: &fields,
    })
}

#[cfg(test)]
mod tests {
    /// ★ T-263: `line:` 술어가 북마크에 먹는다(1부터 세는 줄) · 낱말 필터는 종전대로.
    #[test]
    fn filter_line_predicate_reaches_bookmarks() {
        use crate::filterbar::Matcher;
        let ok =
            |q: &str, line0: u32| super::bookmark_matches(&Matcher::plain(q), "load orders", line0);
        assert!(ok("line:12", 11) && !ok("line:12", 12));
        assert!(ok("line>100", 100) && !ok("line>100", 99));
        assert!(ok("orders line:10..20", 9) && !ok("nope line:10..20", 9));
        assert!(ok("orders", 0) && !ok("nope", 0));
    }
    use super::*;

    fn panel_with_one_item() -> (BookmarksPanel, usize) {
        let mut p = BookmarksPanel::new();
        p.set_visible(true);
        p.set_bounds(Rect::new(0, 0, 300, 600), 1.0);
        let mut store = Store::new();
        let anchor = nsql_bookmarks::make_anchor(
            &["a", "b", "c"],
            1,
            0,
            &nsql_bookmarks::RelocateOpts::default(),
        );
        store
            .add(
                DocKey::File {
                    path: "C:/x/a.sql".into(),
                },
                anchor,
                1,
                true,
                100,
                1000,
            )
            .expect("add");
        p.sync(&store);
        let r = p
            .rows
            .iter()
            .position(|r| matches!(r, Row::Item { .. }))
            .expect("item row");
        (p, r)
    }

    /// 그룹 둘(기본 + "B") · 항목 하나(기본 그룹) — 행 = Group1 · Doc · Item · Group2.
    fn panel_two_groups() -> (BookmarksPanel, usize, usize, usize) {
        let mut p = BookmarksPanel::new();
        p.set_visible(true);
        p.set_bounds(Rect::new(0, 0, 300, 600), 1.0);
        let mut store = Store::new();
        let anchor = nsql_bookmarks::make_anchor(
            &["a", "b", "c"],
            1,
            0,
            &nsql_bookmarks::RelocateOpts::default(),
        );
        store
            .add(DocKey::file("C:/x/a.sql"), anchor, 1, true, 100, 1000)
            .expect("add");
        store.add_group("B");
        p.sync(&store);
        let item = p
            .rows
            .iter()
            .position(|r| matches!(r, Row::Item { .. }))
            .expect("item row");
        let g1 = p
            .rows
            .iter()
            .position(|r| matches!(r, Row::Group { id: 1, .. }))
            .expect("group 1 row");
        let g2 = p
            .rows
            .iter()
            .position(|r| matches!(r, Row::Group { id: 2, .. }))
            .expect("group 2 row");
        (p, item, g1, g2)
    }

    fn row_center(p: &BookmarksPanel, r: usize) -> (i32, i32) {
        (
            p.list_rect.x + 120,
            p.list_rect.y + r as i32 * p.row_h + p.row_h / 2,
        )
    }

    /// ★ T-167 B4b 드래그(10-31 · 69 §6-5): 항목을 눌러 4px 넘게 끌어 다른 그룹 행에 놓으면 `MoveGroup` · 같은 그룹에 놓으면 아무것도 없음 ·
    /// 문턱 전 놓기 = 평소 클릭(미리보기 Goto만) · Esc = 취소(칩 걷고 아무것도 바꾸지 않음 · C-27).
    #[test]
    fn drag_item_to_other_group_moves_and_escape_cancels() {
        let (mut p, item, _g1, g2) = panel_two_groups();
        let (x, y) = row_center(&p, item);
        let (tx, ty) = row_center(&p, g2);
        let down = InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        };
        // 끌어서 그룹 2에 놓기.
        p.on_event(&down);
        p.on_event(&InputEvent::MouseMove { x: x + 2, y: y + 1 });
        assert!(!p.dragging(), "문턱 전");
        p.on_event(&InputEvent::MouseMove { x: tx, y: ty });
        assert!(p.dragging());
        p.on_event(&InputEvent::MouseUp { x: tx, y: ty });
        let acts: Vec<BmAction> = std::iter::from_fn(|| p.take_action()).collect();
        assert!(
            acts.contains(&BmAction::MoveGroup(1, 2)),
            "그룹 2로 이동: {acts:?}"
        );
        assert!(!p.dragging());
        // 같은 그룹(자기 문서 행)에 놓기 = 이동 없음.
        p.on_event(&down);
        p.on_event(&InputEvent::MouseMove { x, y: y - 40 });
        p.on_event(&InputEvent::MouseUp { x, y: y - 40 });
        let acts: Vec<BmAction> = std::iter::from_fn(|| p.take_action()).collect();
        assert!(
            !acts.iter().any(|a| matches!(a, BmAction::MoveGroup(..))),
            "{acts:?}"
        );
        // Esc = 취소.
        p.on_event(&down);
        p.on_event(&InputEvent::MouseMove { x: tx, y: ty });
        assert!(p.dragging());
        assert!(p.on_event(&InputEvent::Key {
            key: CtlKey::Escape,
            shift: false,
            primary: false,
        }));
        assert!(!p.dragging());
        p.on_event(&InputEvent::MouseUp { x: tx, y: ty });
        let acts: Vec<BmAction> = std::iter::from_fn(|| p.take_action()).collect();
        assert!(
            !acts.iter().any(|a| matches!(a, BmAction::MoveGroup(..))),
            "Esc 뒤 놓기 = 아무것도 없음: {acts:?}"
        );
    }

    /// ★ T-167 B4c 그룹 순서 드래그(10-31 · 69 §6-7): 그룹 2를 그룹 1 행 **위쪽 절반**에 놓으면 `ReorderGroup(2, Some(1))` ·
    /// 그룹 1을 그룹 2 행 아래쪽 절반에 놓으면 맨 뒤(`None`) · 자기 앞 = 아무것도 없음 · 문서 행 위에 놓으면 그 그룹 다음 앞.
    #[test]
    fn drag_group_reorders() {
        let (mut p, item, g1, g2) = panel_two_groups();
        let (x, y2) = row_center(&p, g2);
        let top1 = p.list_rect.y + g1 as i32 * p.row_h + 2;
        p.on_event(&InputEvent::MouseDown {
            x,
            y: y2,
            shift: false,
            primary: false,
        });
        p.on_event(&InputEvent::MouseMove { x, y: top1 });
        p.on_event(&InputEvent::MouseUp { x, y: top1 });
        let acts: Vec<BmAction> = std::iter::from_fn(|| p.take_action()).collect();
        assert_eq!(acts, vec![BmAction::ReorderGroup(2, Some(1))]);
        // 그룹 1 → 그룹 2 행 아래쪽 절반 = 맨 뒤.
        let (_, y1) = row_center(&p, g1);
        let low2 = p.list_rect.y + g2 as i32 * p.row_h + p.row_h - 2;
        p.on_event(&InputEvent::MouseDown {
            x,
            y: y1,
            shift: false,
            primary: false,
        });
        p.on_event(&InputEvent::MouseMove { x, y: low2 });
        p.on_event(&InputEvent::MouseUp { x, y: low2 });
        let acts: Vec<BmAction> = std::iter::from_fn(|| p.take_action()).collect();
        assert_eq!(acts, vec![BmAction::ReorderGroup(1, None)]);
        // 그룹 2 → 그룹 1의 항목 행 위 = 그룹 1 다음(= 그룹 2 자기 앞) → 아무것도 없음.
        let (_, yi) = row_center(&p, item);
        p.on_event(&InputEvent::MouseDown {
            x,
            y: y2,
            shift: false,
            primary: false,
        });
        p.on_event(&InputEvent::MouseMove { x, y: yi });
        p.on_event(&InputEvent::MouseUp { x, y: yi });
        let acts: Vec<BmAction> = std::iter::from_fn(|| p.take_action()).collect();
        assert!(acts.is_empty(), "{acts:?}");
    }

    /// ← 로 펼친 문서 행을 접으면 그 행이 선택된 채 남고, 한 번 더 ← = 그룹 행으로(사용자 10-20 실기 결함 ·
    /// 종전 = `rebuild`가 항목 행 선택만 되살려 문서/그룹 행에서 접으면 선택이 사라짐). 그룹 접기도 같은 규칙.
    #[test]
    fn left_fold_keeps_selection_on_doc_then_group() {
        let (mut p, item) = panel_with_one_item();
        let left = InputEvent::Key {
            key: CtlKey::Left,
            shift: false,
            primary: false,
        };
        p.sel = Some(item);
        p.on_event(&left); // 항목 → 문서 행
        let doc = p.sel.expect("doc selected");
        assert!(matches!(p.rows[doc], Row::Doc { expanded: true, .. }));
        p.on_event(&left); // 문서 접기 — 선택 유지
        let r = p.sel.expect("selection kept after folding doc");
        assert_eq!(r, doc);
        assert!(matches!(
            p.rows[r],
            Row::Doc {
                expanded: false,
                ..
            }
        ));
        p.on_event(&left); // 접힌 문서 → 그룹 행
        let g = p.sel.expect("group selected");
        assert!(matches!(p.rows[g], Row::Group { expanded: true, .. }));
        p.on_event(&left); // 그룹 접기 — 선택 유지
        let r = p.sel.expect("selection kept after folding group");
        assert!(matches!(
            p.rows[r],
            Row::Group {
                expanded: false,
                ..
            }
        ));
    }

    /// 선택한 항목이 접혀 숨으면 보이는 상위 행으로(문서 → 그룹).
    #[test]
    fn hidden_item_selection_moves_to_visible_parent() {
        let (mut p, item) = panel_with_one_item();
        p.sel = Some(item);
        let g = p
            .rows
            .iter()
            .position(|r| matches!(r, Row::Group { .. }))
            .expect("group row");
        p.toggle_fold(g);
        let r = p.sel.expect("selection moved, not lost");
        assert!(matches!(p.rows[r], Row::Group { .. }));
    }

    /// 한 번 클릭 = 미리보기(`permanent=false`) · 같은 행을 간격 안에 다시 = 정식 탭(`true`) · 세 번째는 새 시작(사용자 09-23).
    #[test]
    fn single_click_preview_double_click_permanent() {
        let (mut p, r) = panel_with_one_item();
        let y = p.list_rect.y + r as i32 * p.row_h + p.row_h / 2;
        let x = p.list_rect.x + 120;
        let down = InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        };
        p.on_event(&down);
        p.on_event(&down);
        p.on_event(&down);
        let acts: Vec<BmAction> = std::iter::from_fn(|| p.take_action()).collect();
        let flags: Vec<bool> = acts
            .iter()
            .map(|a| match a {
                BmAction::Goto(_, perm) => *perm,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(flags, vec![false, true, false]);
    }

    /// 이름 없는 탭의 북마크는 탭 **id**로만 묶이고 문서 행 이름은 표시할 때 지금 탭 제목에서 찾는다(사용자 09-23 "Script_5 ↔ *NoName1") —
    /// 탭 이름이 바뀌면 행 이름도 따라오고 · 접힘 상태(열쇠 기준)는 유지되며 · 탭이 닫히면 "(closed tab #id)".
    #[test]
    fn scratch_doc_row_follows_current_tab_title() {
        let mut p = BookmarksPanel::new();
        p.set_visible(true);
        p.set_bounds(Rect::new(0, 0, 300, 600), 1.0);
        let mut store = Store::new();
        let anchor = nsql_bookmarks::make_anchor(
            &["a", "b", "c"],
            1,
            0,
            &nsql_bookmarks::RelocateOpts::default(),
        );
        store
            .add(DocKey::Scratch { tab: 7 }, anchor, 1, true, 100, 1000)
            .expect("add");
        let doc_name = |p: &BookmarksPanel| {
            p.rows
                .iter()
                .find_map(|r| match r {
                    Row::Doc { name, expanded, .. } => Some((name.clone(), *expanded)),
                    _ => None,
                })
                .expect("doc row")
        };
        p.set_tab_titles(vec![(7, "Script_5".into())]);
        p.sync(&store);
        assert_eq!(doc_name(&p), ("Script_5".into(), true));
        // 문서 행 접기 → 탭 이름 변경 → 이름은 새것 · 접힘은 그대로(열쇠 기준).
        let r = p
            .rows
            .iter()
            .position(|r| matches!(r, Row::Doc { .. }))
            .expect("doc row");
        p.toggle_fold(r);
        assert!(p.set_tab_titles(vec![(7, "NoName1".into())]));
        assert_eq!(doc_name(&p), ("NoName1".into(), false));
        // 같은 표를 다시 주면 아무것도 안 한다 · 탭이 닫히면 닫힌 탭 표시.
        assert!(!p.set_tab_titles(vec![(7, "NoName1".into())]));
        p.set_tab_titles(Vec::new());
        assert_eq!(doc_name(&p).0, tf(Msg::BmTabGone, &["7"]));
    }

    /// Enter = 정식 탭(프로젝트 탐색기 Enter와 같음).
    #[test]
    fn enter_opens_permanent() {
        let (mut p, r) = panel_with_one_item();
        p.sel = Some(r);
        p.on_event(&InputEvent::Key {
            key: CtlKey::Enter,
            shift: false,
            primary: false,
        });
        assert!(matches!(p.take_action(), Some(BmAction::Goto(_, true))));
    }
}
