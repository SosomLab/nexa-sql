//! 영역 문구(T-550 · D-581 · docs/130) — **새 문구는 여기 영역 파일에 한 줄로** 더한다.
//!
//! 큰 열거형 [`Msg`](crate::Msg)에 변이를 더하면 그것을 쓰는 본체 전체가 다시 컴파일된다(12-04 실측 = 32 s). 영역 열거형에
//! 더하면 그 영역을 쓰는 함수만 다시 컴파일된다(≈10 s). 영역 문구는 `Msg::Area(영역, 번호)`로 바뀌어 `Msg`를 받는 자리
//! (설정 라벨 · 메뉴 · `t` · `tf`)에 그대로 들어간다.
//!
//! 새 영역 = ① `area/<이름>.rs`에 [`area_msgs!`](crate::area_msgs) 한 벌 ② 아래 `mod` + `pub use` ③ [`AREAS`]에 한 줄.
//! 영역 번호(`u8`)는 한 번 쓰면 바꾸지 않는다(로그 · 덤프에 찍힌다) · 255는 시험용.
//! 영역 = 기능 하나(창 · 패널 · 명령 묶음) — 쓰는 파일이 열 개를 넘으면 더 쪼갠다.

mod ai_approval;
mod ai_attach;
mod ai_files;
mod cli_project;
mod conn_env;
mod edit_now;
mod explorer_filter;
mod grid_filter;
mod pathvars;
mod prefs;
mod run_vars;
mod runwatch;
mod search_cap;
mod set_editor;
mod set_ext;
mod set_intel;
mod set_mssql;
mod set_pg;
mod set_project;
mod set_window;
mod tbe2;
pub use ai_approval::AiApprovalMsg;
pub use ai_attach::AiAttachMsg;
pub use ai_files::AiFilesMsg;
pub use cli_project::CliProjectMsg;
pub use conn_env::ConnEnvMsg;
pub use edit_now::EditNowMsg;
pub use explorer_filter::ExplorerFilterMsg;
pub use grid_filter::GridFilterMsg;
pub use pathvars::PathVarsMsg;
pub use prefs::PrefsMsg;
pub use run_vars::RunVarsMsg;
pub use runwatch::RunWatchMsg;
pub use search_cap::SearchCapMsg;
pub use set_editor::SetEditorMsg;
pub use set_ext::SetExtMsg;
pub use set_intel::SetIntelMsg;
pub use set_mssql::SetMssqlMsg;
pub use set_pg::SetPgMsg;
pub use set_project::SetProjectMsg;
pub use set_window::SetWindowMsg;
pub use tbe2::Tbe2Msg;

/// 등록된 영역 전부: (영역 번호, 이름, `[영어, 한국어]` 표). 번호 중복 · 빈 영어 칸은 시험이 잡는다.
pub const AREAS: &[(u8, &str, &[[&str; 2]])] = &[
    (SetMssqlMsg::AREA, "set_mssql", SetMssqlMsg::ROWS),
    (SetProjectMsg::AREA, "set_project", SetProjectMsg::ROWS),
    (PathVarsMsg::AREA, "pathvars", PathVarsMsg::ROWS),
    (CliProjectMsg::AREA, "cli_project", CliProjectMsg::ROWS),
    (SetExtMsg::AREA, "set_ext", SetExtMsg::ROWS),
    (Tbe2Msg::AREA, "tbe2", Tbe2Msg::ROWS),
    (AiFilesMsg::AREA, "ai_files", AiFilesMsg::ROWS),
    (EditNowMsg::AREA, "edit_now", EditNowMsg::ROWS),
    (GridFilterMsg::AREA, "grid_filter", GridFilterMsg::ROWS),
    (ConnEnvMsg::AREA, "conn_env", ConnEnvMsg::ROWS),
    (SetPgMsg::AREA, "set_pg", SetPgMsg::ROWS),
    (RunWatchMsg::AREA, "runwatch", RunWatchMsg::ROWS),
    (SearchCapMsg::AREA, "search_cap", SearchCapMsg::ROWS),
    (AiApprovalMsg::AREA, "ai_approval", AiApprovalMsg::ROWS),
    (AiAttachMsg::AREA, "ai_attach", AiAttachMsg::ROWS),
    (RunVarsMsg::AREA, "run_vars", RunVarsMsg::ROWS),
    (
        ExplorerFilterMsg::AREA,
        "explorer_filter",
        ExplorerFilterMsg::ROWS,
    ),
    (SetWindowMsg::AREA, "set_window", SetWindowMsg::ROWS),
    (PrefsMsg::AREA, "prefs", PrefsMsg::ROWS),
    (SetEditorMsg::AREA, "set_editor", SetEditorMsg::ROWS),
    (SetIntelMsg::AREA, "set_intel", SetIntelMsg::ROWS),
    #[cfg(test)]
    (tests::TestMsg::AREA, "test", tests::TestMsg::ROWS),
];

/// `Msg::Area(영역, 번호)`의 글 — 없는 영역 · 범위 밖 번호는 빈 글(전수 시험이 등록 누락을 잡는다).
pub(crate) fn row(area: u8, i: u16) -> [&'static str; 2] {
    AREAS
        .iter()
        .find(|a| a.0 == area)
        .and_then(|a| a.2.get(usize::from(i)))
        .copied()
        .unwrap_or(["", ""])
}

/// 등록된 영역 문구 전부를 `Msg` 값으로(검색 · 전수 시험용).
pub fn all() -> impl Iterator<Item = crate::Msg> {
    AREAS
        .iter()
        .flat_map(|a| (0..a.2.len()).map(move |i| crate::Msg::Area(a.0, i as u16)))
}

/// 영역 열거형 한 벌을 만든다 — 열거형 · 글 표 `ROWS` · `From<영역> for Msg`. **문구 하나 = 한 줄**(열거형과 글이 한 번에 만들어져
/// 순서가 어긋날 수 없다).
///
/// ```ignore
/// nsql_i18n::area_msgs! { TbeMsg: 1 {
///     ColComment => ["Comment", "코멘트"],
/// } }
/// ```
#[macro_export]
macro_rules! area_msgs {
    ($(#[$meta:meta])* $name:ident : $area:literal { $($(#[$vmeta:meta])* $v:ident => [$en:literal, $ko:literal]),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum $name { $($(#[$vmeta])* $v),* }
        impl $name {
            /// 영역 번호.
            pub const AREA: u8 = $area;
            /// `[영어, 한국어]` — 열거형 선언 순서.
            pub const ROWS: &'static [[&'static str; 2]] = &[$([$en, $ko]),*];
            /// `Msg` 값으로(상수 자리용 — 설정 레지스트리 같은 `const` 표에서는 `.into()`를 못 쓴다).
            #[must_use]
            pub const fn msg(self) -> $crate::Msg {
                $crate::Msg::Area($area, self as u16)
            }
        }
        impl From<$name> for $crate::Msg {
            fn from(m: $name) -> $crate::Msg {
                $crate::Msg::Area($area, m as u16)
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use crate::{tf, tr, Lang, Msg};

    crate::area_msgs! {
        /// 시험용 영역(255).
        TestMsg: 255 {
            Hello => ["Hello {0}", "안녕 {0}"],
            OnlyEn => ["Only English", ""],
        }
    }

    #[test]
    fn area_message_reads_like_a_plain_msg() {
        let m: Msg = TestMsg::Hello.into();
        assert_eq!(m, Msg::Area(255, 0));
        assert_eq!(tr(Lang::En, m), "Hello {0}");
        assert_eq!(tr(Lang::Ko, m), "안녕 {0}");
        assert_eq!(tr(Lang::Ko, TestMsg::OnlyEn.into()), "Only English");
        crate::set_lang(Lang::En);
        assert_eq!(tf(TestMsg::Hello.into(), &["x"]), "Hello x");
    }

    #[test]
    fn unknown_area_or_index_is_empty_not_a_panic() {
        assert_eq!(tr(Lang::En, Msg::Area(254, 0)), "");
        assert_eq!(tr(Lang::En, Msg::Area(255, 999)), "");
    }

    #[test]
    fn every_area_is_unique_and_every_row_is_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for (id, name, rows) in super::AREAS {
            assert!(seen.insert(*id), "영역 번호 {id}({name})가 두 번 등록됐다");
            assert!(!rows.is_empty(), "영역 {name}: 문구가 없다");
            for (i, row) in rows.iter().enumerate() {
                assert!(!row[0].is_empty(), "영역 {name} #{i}: 영어 칸이 비었다");
                if !row[1].is_empty() {
                    for k in 0..4 {
                        let p = format!("{{{k}}}");
                        assert_eq!(
                            row[0].contains(&p),
                            row[1].contains(&p),
                            "영역 {name} #{i}: {p} 자리표시자 불일치"
                        );
                    }
                }
            }
        }
        assert_eq!(
            super::all().count(),
            super::AREAS.iter().map(|a| a.2.len()).sum::<usize>()
        );
    }
}
