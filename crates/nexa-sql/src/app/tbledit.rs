//! 테이블 구조 편집기의 호스트 쪽(docs/119 · 화면 부품 = `tbledit_view.rs` · 문장 생성 = `nsql-ddl`).
//!
//! 흐름 = 탐색기 ▸ 구조 편집…/새 테이블… → 뷰 탭(`tbl:<서버>/<스키마>.<이름>`) → 백그라운드 메타 세션이 구조를 읽어 채움 →
//! 편집(모델만) → [적용…] = **서버 재확인 + 위험 검사 질의**(같은 요청 하나) → 미리보기 창(스크립트 + 경고 머리 주석) →
//! [적용] = 그 서버의 세션으로 **문장을 하나씩**(문지기 · 운영 확인 · 객체 백업 = 보통 실행과 같은 길) · 오류가 나면 거기서
//! 멈춘다(D-321 · 자동 되돌리기 없음) → 끝나면 구조를 다시 읽는다(성공 = 편집 모델 초기화 · 실패 = 남은 편집 유지).
//! 테이블 재생성은 하지 않는다(D-318) — 방언이 못 하는 변경은 문장이 되지 않고 화면의 경고 줄로만 남는다.

use crate::tbledit_view::{Section, TableEditView, TbAction};
use crate::App;
use nexa_ctl::geom::Point;
use nexa_ctl::{InputEvent, TextBox};
use nsql_catalog::TableEditData;
use nsql_core::Dialect;
use nsql_ddl::{CheckKind, KeyKind, Reason, Risk};
use nsql_i18n::{t, tf, Msg};
use nsql_script::ConnectSpec;

/// 뷰 탭 열쇠 접두.
pub(crate) const KEY_PREFIX: &str = "tbl:";

/// 서버 응답을 기다리는 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TbPending {
    None,
    /// 처음 열기 · [새로 고침].
    Load,
    /// [적용…] 직전의 서버 재확인 + 위험 검사.
    PreApply,
    /// 적용 뒤 다시 읽기(`ok` = 전부 성공).
    Reload {
        ok: bool,
    },
}

/// 편집기 탭 하나의 상태.
#[derive(Debug)]
pub(crate) struct TbTab {
    pub view: TableEditView,
    pub server: Option<ConnectSpec>,
    pub pending: TbPending,
    /// 위험 검사 질의의 뜻(응답의 행 수와 같은 순서).
    checks: Vec<(CheckKind, String)>,
    /// 편집 모델 밖에서 컬럼에 기대는 것(SQL Server · 컬럼 이름 → 무엇) — 미리보기 머리의 사전 경고가 쓴다.
    col_deps: Vec<(String, String)>,
    /// 방금 적용한 계획이 이름을 바꿨을 때의 옛 이름 — 새 이름으로 다시 읽다가 실패하면(고친 스크립트가 이름 변경을 뺐다)
    /// 이 이름으로 한 번 더 읽는다. 읽기에 성공하면 비운다.
    renamed_from: Option<String>,
    /// 탭을 열 때 실행 세션이 서 있던 DB(SQL Server · 모르면 `None`) — 적용 직전에 세션의 DB 가 이것과 다르면 보내지 않는다
    /// (연 뒤의 `USE` = 읽은 표와 다른 DB 의 같은 이름 표에 변경이 나간다).
    db: Option<String>,
}

/// 적용 중인 문장 열(한 번에 하나 · 세션 하나).
#[derive(Debug)]
pub(crate) struct TbRun {
    key: String,
    sid: u64,
    stmts: Vec<String>,
    /// 다음에 보낼 문장 자리(= 지금까지 보낸 수).
    next: usize,
    /// 사용자가 미리보기에서 고친 스크립트인가.
    edited: bool,
    /// 고친 스크립트의 원문(주석 포함 · 12-01) — 문장을 전부 보냈으면 보관 글에 이것을 그대로 남긴다(`edited`일 때만).
    edited_src: Option<String>,
    /// SQLite 테이블 재생성(132 §8)이면 실행기에 통째로 넘긴 묶음 — 문장을 하나씩 보내지 않는다(`stmts`는 보관 · 기록용).
    rebuild: bool,
}

/// 재생성 보고의 한 줄 글(순수 · 상태줄 · 기록 · 토스트 공용): 커밋 = 유지한 행 수 · 시작 거절 · 되돌림 · 되돌리기 실패.
pub(crate) fn rebuild_report_text(rep: &nsql_run::rebuild::RebuildReport, view: bool) -> String {
    use nsql_i18n::area::Tbe2Msg as M;
    use nsql_run::rebuild::{RebuildDenied as D, RebuildFail as F};
    let mut s = if rep.committed && view {
        t(M::RebuildViewDone.msg()).to_string()
    } else if rep.committed {
        tf(M::RebuildDone.msg(), &[&rep.rows.to_string()])
    } else if let Some(d) = rep.denied {
        let why = t(match d {
            D::NotSqlite => M::DeniedNotSqlite.msg(),
            D::ReadOnly => M::DeniedReadOnly.msg(),
            D::TxOpen => M::DeniedTxOpen.msg(),
            D::NoSession => M::DeniedNoSession.msg(),
        });
        tf(M::RebuildDenied.msg(), &[why])
    } else {
        let why = match &rep.fail {
            Some(F::ForeignKeysStillOn) => t(M::FailFkStillOn.msg()).to_string(),
            Some(F::RowCount { before, after }) => tf(
                M::FailRowCount.msg(),
                &[&before.to_string(), &after.to_string()],
            ),
            Some(F::CountUnknown) => t(M::FailCountUnknown.msg()).to_string(),
            Some(F::ForeignKeyViolations(n)) => tf(M::FailFkViolations.msg(), &[&n.to_string()]),
            Some(F::ViewBroken(v)) => tf(M::FailViewBroken.msg(), &[v]),
            Some(F::Statement { step, message }) => tf(M::FailStatement.msg(), &[step, message]),
            None => String::new(),
        };
        if rep.rollback_needed {
            tf(M::RebuildRollbackNeeded.msg(), &[&why])
        } else {
            tf(M::RebuildFailed.msg(), &[&why])
        }
    };
    if rep.fk_restore_failed {
        s.push(' ');
        s.push_str(t(M::RebuildFkOff.msg()));
    }
    s
}

/// 보관할 스크립트 본문(순수 · 12-01): 고친 스크립트를 **끝까지 보냈으면** 사용자가 쓴 글 그대로(주석 보존) · 도중에 멈췄으면
/// 보낸 문장만(보내지 않은 문장이 "실행한 스크립트"에 남지 않게).
pub(crate) fn applied_body<'a>(
    edited_src: Option<&'a str>,
    sent: usize,
    total: usize,
    sent_script: &'a str,
) -> std::borrow::Cow<'a, str> {
    match edited_src {
        Some(src) if sent >= total => {
            let mut s = src.trim_end().to_string();
            s.push('\n');
            std::borrow::Cow::Owned(s)
        }
        _ => std::borrow::Cow::Borrowed(sent_script),
    }
}

/// 탐색기 객체 종류 → 구조 편집기가 여는 종류(132 §3-1 · 그 밖 = 구조 편집기 대상이 아니다).
pub(crate) fn edit_kind_of(kind: nsql_catalog::ObjectKind) -> Option<nsql_ddl::EditKind> {
    use nsql_catalog::ObjectKind as K;
    match kind {
        K::Table => Some(nsql_ddl::EditKind::Table),
        K::View => Some(nsql_ddl::EditKind::View),
        K::Sequence => Some(nsql_ddl::EditKind::Sequence),
        _ => None,
    }
}

/// 그 종류의 객체에 "구조 편집" 진입(우클릭 · 상세 패널 · 카드 · 팔레트)을 보이는가 — **진입 자리 전부가 이 함수 하나를 쓴다**
/// (자리마다 종류를 따로 견주다가 팔레트 경로만 빠졌던 것 = 12-06). 열리는 것 = 테이블 · 시퀀스 · 뷰(132 S-3 · S-4).
/// 방언이 그 종류를 못 다루면 여는 쪽이 상태줄로 알린다(`caps(d).edits`).
pub(crate) fn edit_entry(kind: nsql_catalog::ObjectKind) -> bool {
    edit_kind_of(kind).is_some()
}

/// 탭 제목(종류별 · 이름 없는 새 객체는 "새 …").
fn tab_title(kind: nsql_ddl::EditKind, unnamed_new: bool, name: &str) -> String {
    use nsql_i18n::area::Tbe2Msg;
    match (kind, unnamed_new) {
        (nsql_ddl::EditKind::Sequence, true) => t(Tbe2Msg::TitleSeqNew.msg()).to_string(),
        (nsql_ddl::EditKind::Sequence, false) => tf(Tbe2Msg::TitleSeq.msg(), &[name]),
        (nsql_ddl::EditKind::View, _) => tf(Tbe2Msg::TitleView.msg(), &[name]),
        (_, true) => t(Msg::TbeTitleNew).to_string(),
        (_, false) => tf(Msg::TbeTitle, &[name]),
    }
}

/// 코어 방언 → 구조 편집기 방언(그 밖 = 읽기 전용으로도 열지 않는다).
pub(crate) fn tb_dialect(d: Dialect) -> Option<nsql_ddl::Dialect> {
    match d {
        Dialect::Oracle => Some(nsql_ddl::Dialect::Oracle),
        Dialect::Postgres => Some(nsql_ddl::Dialect::Postgres),
        Dialect::Mssql => Some(nsql_ddl::Dialect::Mssql),
        Dialect::Mysql => Some(nsql_ddl::Dialect::Mysql),
        Dialect::Sqlite => Some(nsql_ddl::Dialect::Sqlite),
        _ => None,
    }
}

/// 읽어 온 인덱스의 방언별 옵션 글(없으면 빈 글).
fn index_options_of(d: &TableEditData, name: &str) -> String {
    d.index_extra
        .iter()
        .flatten()
        .find(|e| e.name == name)
        .map(|e| e.options.clone())
        .unwrap_or_default()
}

/// 읽어 온 인덱스 코멘트(없으면 빈 글).
fn index_comment_of(d: &TableEditData, name: &str) -> String {
    d.index_comment
        .iter()
        .flatten()
        .find(|(n, _)| n == name)
        .map(|(_, c)| c.clone())
        .unwrap_or_default()
}

/// 카탈로그가 읽은 것 → 편집 모델. 제약에 딸린 인덱스(기본 키·유니크와 같은 이름 · MySQL `PRIMARY`)는 인덱스 목록에서 뺀다
/// (제약을 지우면 함께 사라지는 것을 따로 지우게 두지 않는다). 순수.
/// 읽어 온 저장 옵션(열쇠 글 · 값) → 모델의 옵션 목록(132 §4). 그 방언의 능력표에 있는 열쇠만 · 표의 순서대로 · 읽은 값이
/// 없는 열쇠는 빈 글. 읽지 못했으면(`None`) 빈 목록 = 편집기가 옵션 섹션을 잠근다.
pub(crate) fn options_model(
    dialect: nsql_ddl::Dialect,
    kind: nsql_ddl::EditKind,
    read: Option<&[(String, String)]>,
) -> Vec<nsql_ddl::TableOption> {
    let Some(read) = read else {
        return Vec::new();
    };
    nsql_ddl::caps(dialect)
        .options_of(kind)
        .iter()
        .map(|spec| nsql_ddl::TableOption {
            key: spec.key,
            value: read
                .iter()
                .find(|(k, _)| k == spec.key.id())
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default(),
        })
        .collect()
}

pub(crate) fn to_model(schema: &str, table: &str, d: &TableEditData) -> nsql_ddl::Table {
    let mut cols: Vec<&nsql_catalog::ColumnInfo> = d.cols.iter().collect();
    cols.sort_by_key(|c| c.position);
    let columns = cols
        .into_iter()
        .map(|c| nsql_ddl::Column {
            name: c.name.clone(),
            data_type: c.data_type.clone(),
            nullable: c.nullable,
            default: c.default.trim().to_string(),
            comment: d
                .detail
                .col_comments
                .iter()
                .find(|(n, _)| *n == c.name)
                .map(|(_, v)| v.clone())
                .unwrap_or_default(),
            origin: None,
        })
        .collect();
    let extra = |name: &str| {
        d.key_extra
            .as_ref()
            .and_then(|x| x.iter().find(|e| e.name == name))
    };
    let mut keys: Vec<nsql_ddl::Key> = d
        .detail
        .keys
        .iter()
        .map(|k| nsql_ddl::Key {
            name: k.name.clone(),
            kind: match k.kind {
                'P' => KeyKind::Primary,
                'U' => KeyKind::Unique,
                'R' => KeyKind::Foreign,
                _ => KeyKind::Check,
            },
            cols: k.cols.clone(),
            // 다른 스키마의 대상이면 덧붙은 속성이 준 `스키마.테이블`을 쓴다(제약 목록 질의는 이름만 준다 — 그대로 다시 만들면 엉뚱한
            // 스키마를 가리키거나 실패한다).
            ref_table: extra(&k.name)
                .map(|e| e.ref_table.clone())
                .filter(|r| !r.is_empty())
                .or_else(|| k.ref_table.clone())
                .unwrap_or_default(),
            ref_cols: k.ref_cols.clone(),
            on_delete: extra(&k.name)
                .map(|e| e.on_delete.clone())
                .unwrap_or_default(),
            on_update: extra(&k.name)
                .map(|e| e.on_update.clone())
                .unwrap_or_default(),
            check: extra(&k.name).map(|e| e.check.clone()).unwrap_or_default(),
            ..nsql_ddl::Key::default()
        })
        .collect();
    // 제약 목록 질의에 안 나온 체크 제약(방언에 따라 키·외래 키만 준다)도 덧붙은 속성에 있으면 보인다 — 지우거나 고칠 수 있게.
    if let Some(x) = &d.key_extra {
        for e in x.iter().filter(|e| e.kind == 'C') {
            if !keys.iter().any(|k| k.name == e.name) {
                keys.push(nsql_ddl::Key {
                    name: e.name.clone(),
                    kind: KeyKind::Check,
                    check: e.check.clone(),
                    ..nsql_ddl::Key::default()
                });
            }
        }
    }
    let indexes = d
        .detail
        .indexes
        .iter()
        .filter(|i| {
            // SQLite가 제약(PRIMARY KEY · UNIQUE)에 붙여 만든 자동 인덱스는 인덱스가 아니라 제약의 그림자다 — 지울 수도 없다.
            i.name != "PRIMARY"
                && !i.name.starts_with("sqlite_autoindex_")
                && !keys.iter().any(|k| {
                    matches!(k.kind, KeyKind::Primary | KeyKind::Unique) && k.name == i.name
                })
        })
        .map(|i| nsql_ddl::Index {
            name: i.name.clone(),
            unique: i.unique,
            // 덧붙은 속성을 읽었고 표현할 수 있는 인덱스면 그쪽 컬럼 목록(정렬 꼬리 `DESC` · Oracle의 숨은 컬럼 이름을 진짜
            // 이름으로)을 쓴다 — 잠긴 인덱스·못 읽은 인덱스는 목록 질의의 것 그대로(고칠 수 없으니 보이기만 한다).
            cols: d
                .index_extra
                .as_ref()
                .and_then(|x| x.iter().find(|e| e.name == i.name))
                .filter(|e| !e.cols.is_empty())
                .map_or_else(|| i.cols.clone(), |e| e.cols.clone()),
            origin: None,
            comment: index_comment_of(d, &i.name),
            options: index_options_of(d, &i.name),
        })
        .collect();
    // ★ 인덱스 목록 질의가 못 본 인덱스(PostgreSQL의 식만으로 된 인덱스 등 · 11-29 실서버)도 보인다 — 속성 질의에는 있다.
    //   이런 인덱스는 늘 잠긴 것(식)이라 이름·삭제만 된다 · 제약이 받치는 인덱스는 위와 같은 규칙으로 뺀다.
    let mut indexes: Vec<nsql_ddl::Index> = indexes;
    for e in d.index_extra.iter().flatten() {
        let key_backed = e.name == "PRIMARY"
            || e.name.starts_with("sqlite_autoindex_")
            || keys
                .iter()
                .any(|k| matches!(k.kind, KeyKind::Primary | KeyKind::Unique) && k.name == e.name);
        if !key_backed && !e.locked.is_empty() && !indexes.iter().any(|i| i.name == e.name) {
            indexes.push(nsql_ddl::Index {
                name: e.name.clone(),
                unique: e.unique.unwrap_or(false),
                cols: e.cols.clone(),
                origin: None,
                comment: index_comment_of(d, &e.name),
                options: e.options.clone(),
            });
        }
    }
    nsql_ddl::Table {
        schema: schema.to_string(),
        name: table.to_string(),
        comment: d.detail.comment.clone().unwrap_or_default(),
        columns,
        keys,
        indexes,
        options: Vec::new(),
        // 파티션(132 §7): 읽은 순서 그대로 · 이름과 경계 절 글.
        partitions: d
            .partitions
            .iter()
            .flat_map(|(_, parts)| parts.iter())
            .map(|(name, bound)| nsql_ddl::Partition {
                name: name.clone(),
                bound: bound.clone(),
                origin: None,
            })
            .collect(),
    }
}

/// 고치면 안 되는 제약들(표현 못 하는 속성이 있는 것)의 이름. 순수.
pub(crate) fn locked_keys(d: &TableEditData) -> Vec<String> {
    let Some(x) = d.key_extra.as_ref() else {
        return Vec::new();
    };
    let mut out: Vec<String> = x
        .iter()
        .filter(|e| e.locked)
        .map(|e| e.name.clone())
        .collect();
    // 제약 목록에는 있는데 덧붙은 속성이 없는 외래 키·체크(질의가 못 본 것 — 예: 이름이 자동으로 붙은 제약)도 잠근다:
    // 식·규칙을 모르는 채로 다시 만들게 두지 않는다.
    for k in d.detail.keys.iter().filter(|k| matches!(k.kind, 'R' | 'C')) {
        if !x.iter().any(|e| e.name == k.name) && !out.contains(&k.name) {
            out.push(k.name.clone());
        }
    }
    out
}

/// 패닉 페이로드의 글(`&str` · `String` · 그 밖 = 빈 글).
pub(crate) fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

/// 구조 편집기 오류 보고 글(영어 고정 · 서버로 보내지 않는다 · 사용자가 열어 보고 전달하는 파일). 순수.
pub(crate) fn crash_report(when: &str, key: &str, what: &str, state: &str) -> String {
    format!(
        "Nexa SQL table editor - internal error report\nTime: {when}\nVersion: {}\nTab: {key}\nError: {}\n\nThe tab was closed; other tabs and sessions were not affected and nothing was sent to the server by this error.\nThe location of the error is in the application log (stderr).\n\n--- editor state at the time ---\n{state}",
        env!("CARGO_PKG_VERSION"),
        if what.is_empty() { "(no message)" } else { what },
    )
}

/// 보고 파일을 쓴다(`<폴더>/objedit-<시각>.txt` · tmp → rename) — 쓴 경로.
pub(crate) fn write_crash_report_in(
    dir: &std::path::Path,
    stamp: &str,
    body: &str,
) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let f = dir.join(format!("objedit-{stamp}.txt"));
    let tmp = f.with_extension("txt.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &f).map_err(|e| e.to_string())?;
    Ok(f)
}

/// 고치면 안 되는 인덱스와 사유 — 표현 못 하는 속성이 있는 것 + 속성 질의가 못 본 것(`U`). 속성을 통째로 못 읽었으면 빈 목록
/// (뷰가 `complete = false`로 전부 잠근다). 순수.
pub(crate) fn locked_indexes(d: &TableEditData) -> Vec<(String, String)> {
    let Some(x) = d.index_extra.as_ref() else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = x
        .iter()
        .filter(|e| !e.locked.is_empty())
        .map(|e| (e.name.clone(), e.locked.clone()))
        .collect();
    for i in &d.detail.indexes {
        if !x.iter().any(|e| e.name == i.name) {
            out.push((i.name.clone(), "U".to_string()));
        }
    }
    out
}

/// 잠긴 제약의 사유(이름, 글자 묶음) — 덧붙은 속성이 말해 주는 것 + 속성을 읽지 못한 제약 = `U`. 순수.
pub(crate) fn lock_reasons(d: &TableEditData) -> Vec<(String, String)> {
    let Some(x) = d.key_extra.as_ref() else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = x
        .iter()
        .filter(|e| e.locked && !e.why.is_empty())
        .map(|e| (e.name.clone(), e.why.clone()))
        .collect();
    for k in d.detail.keys.iter().filter(|k| matches!(k.kind, 'R' | 'C')) {
        if !x.iter().any(|e| e.name == k.name) {
            out.push((k.name.clone(), "U".to_string()));
        }
    }
    out
}

/// ★ SQL Server 사전 경고(119 §10-4 실측 "인덱스가 걸린 컬럼의 NULL → NOT NULL을 서버가 막는다"): 타입·NULL 허용을 바꾸는
/// 컬럼이 **이미 읽은 모델의** 인덱스·제약에 들어 있으면 머리 주석에 한 줄씩 — 서버가 `ALTER COLUMN`을 거절할 수 있다고 알린다
/// (문장은 그대로 낸다 · 막지 않는다). 포함 컬럼(INCLUDE) · 필터 · 들어오는 외래 키 · 통계는 모델에 없어 보지 못한다. 순수.
pub(crate) fn mssql_bound_notes(
    d: nsql_ddl::Dialect,
    orig: &nsql_ddl::Table,
    edit: &nsql_ddl::Table,
    deps: &[(String, String)],
) -> String {
    if d != nsql_ddl::Dialect::Mssql {
        return String::new();
    }
    let mut out = String::new();
    for c in &edit.columns {
        let Some(was) = c
            .origin
            .as_deref()
            .and_then(|o| orig.columns.iter().find(|x| x.name == o))
        else {
            continue;
        };
        // ★ 이름 바꾸기(12-05 실서버): 계산 컬럼의 식이 쓰는 컬럼은 `sp_rename`이 거절된다(Msg 15336 "participates in enforced
        //   dependencies") — 필터 인덱스 · 체크 제약과 달리 자동으로 지우고 다시 만들지 않는다(계산 컬럼에 걸린 인덱스 · 값에
        //   영향) → 미리 알린다. 기본값 제약 · 통계가 걸린 컬럼은 이름을 바꿀 수 있다(같은 날 확인).
        if c.name != was.name {
            let computed: Vec<&str> = deps
                .iter()
                .filter(|(col, what)| {
                    col.eq_ignore_ascii_case(&was.name) && what.starts_with("computed column ")
                })
                .map(|(_, w)| w.as_str())
                .collect();
            if !computed.is_empty() {
                out.push_str(&format!(
                    "-- NOTE: column {} is used by {} - SQL Server refuses to rename a column that a computed column depends on (Msg 15336). Drop the computed column first and add it back afterwards, or keep the name.\n",
                    was.name,
                    computed.join(", ")
                ));
            }
        }
        if was.nullable == c.nullable
            && nsql_ddl::norm_type(&was.data_type) == nsql_ddl::norm_type(&c.data_type)
        {
            continue;
        }
        let has = |cols: &[String]| {
            cols.iter().any(|x| {
                nsql_ddl::split_index_col(x)
                    .0
                    .eq_ignore_ascii_case(&was.name)
            })
        };
        // 인덱스 = 키 컬럼 · 포함 컬럼(`INCLUDE`) · 필터 조건이 그 컬럼을 말하는 것(12-03 · 옵션 글에서).
        let in_options = |i: &nsql_ddl::Index| {
            nsql_ddl::parse_index_options(&i.options).is_some_and(|o| {
                o.include.iter().any(|x| x.eq_ignore_ascii_case(&was.name))
                    || mentions_column(&o.filter, &was.name)
            })
        };
        let mut users: Vec<&str> = orig
            .indexes
            .iter()
            .filter(|i| has(&i.cols) || in_options(i))
            .map(|i| i.name.as_str())
            .collect();
        users.extend(
            orig.keys
                .iter()
                .filter(|k| has(&k.cols))
                .map(|k| k.name.as_str()),
        );
        // 편집 모델 밖의 것(들어오는 외래 키 · 사용자 통계 · 계산 열 — 카탈로그가 읽어 온 글 그대로).
        users.extend(
            deps.iter()
                .filter(|(c, _)| c.eq_ignore_ascii_case(&was.name))
                .map(|(_, w)| w.as_str()),
        );
        if !users.is_empty() {
            out.push_str(&format!(
                "-- NOTE: column {} is used by {} - SQL Server can refuse ALTER COLUMN while an index or constraint depends on the column. If it does, drop that object first and add it back afterwards.\n",
                was.name,
                users.join(", ")
            ));
        }
    }
    out
}

/// 조건 글이 그 컬럼을 말하는가 — 이름이 낱말 경계로 나온다(`[qty]>(0)` · `qty > 0` · 대소문자 무시 · `qty2`는 아님). 순수.
fn mentions_column(text: &str, col: &str) -> bool {
    if col.is_empty() {
        return false;
    }
    let (t, c) = (text.to_ascii_lowercase(), col.to_ascii_lowercase());
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut from = 0;
    while let Some(i) = t[from..].find(&c) {
        let at = from + i;
        let before = t[..at].chars().next_back().is_none_or(|ch| !word(ch));
        let after = t[at + c.len()..].chars().next().is_none_or(|ch| !word(ch));
        if before && after {
            return true;
        }
        from = at + c.len().max(1);
    }
    false
}

/// 미리보기 머리 주석(영어 고정 = 스크립트의 일부 · 파일로 저장·보관된다): 위험 등급 · 0이 아닌 검사 결과 · 막힌 변경. 순수.
pub(crate) fn preview_header(
    table: &str,
    plan: &nsql_ddl::Plan,
    checks: &[(CheckKind, String)],
    counts: &[Option<u64>],
    prod: bool,
    notes: &str,
) -> String {
    let mut s = format!(
        "-- Nexa SQL table editor: {table} - {} statement(s)\n",
        plan.stmts.len()
    );
    if prod {
        s.push_str("-- PRODUCTION connection.\n");
    }
    match plan.risk() {
        Risk::Danger => {
            s.push_str("-- DANGER: this script removes data (dropped column or shortened type).\n")
        }
        Risk::Warn => {
            s.push_str("-- WARNING: some statements can fail or take long on existing data.\n")
        }
        Risk::Safe => {}
    }
    for ((kind, target), n) in checks.iter().zip(counts) {
        match (kind, n) {
            (_, None) => s.push_str(&format!(
                "-- check failed for {target} (could not count rows)\n"
            )),
            (_, Some(0)) => {}
            (CheckKind::NullRows, Some(n)) => {
                s.push_str(&format!(
                    "-- {target}: {n} row(s) are NULL - NOT NULL will fail\n"
                ));
            }
            (CheckKind::ValueRows, Some(n)) => {
                s.push_str(&format!(
                    "-- {target}: {n} row(s) have a value - DROP COLUMN deletes them\n"
                ));
            }
            (CheckKind::TableRows, Some(n)) => s.push_str(&format!(
                "-- {target}: table has {n} row(s) - adding NOT NULL without a default will fail\n"
            )),
            (CheckKind::PartitionRows, Some(n)) => s.push_str(&format!(
                "-- partition {target}: {n} row(s) - DROP PARTITION deletes them (the backup holds the definition only, not the rows)\n"
            )),
            (CheckKind::RewriteRows, Some(n)) => s.push_str(&format!(
                "-- {target}: the table has {n} row(s) - this change rewrites all of them and may lock the table\n"
            )),
            (CheckKind::Dependents, Some(n)) => s.push_str(&format!(
                "-- view {target}: {n} object(s) depend on it - they can break after the rename (they still use the old name)\n"
            )),
            (CheckKind::DuplicateKeys, Some(n)) => {
                s.push_str(&format!(
                    "-- {target}: {n} duplicate key group(s) - the constraint will fail\n"
                ));
            }
        }
    }
    // 제약을 고치면 DROP 뒤 ADD로 나간다 — ADD가 기존 데이터 때문에 실패하면 제약이 **없는 채로** 멈춘다(11-28 실서버 3방언).
    if plan.stmts.iter().any(|st| {
        let u = st.sql.to_ascii_uppercase();
        u.contains(" DROP CONSTRAINT ")
            || u.contains(" DROP FOREIGN KEY ")
            || u.contains(" DROP CHECK ")
            || u.contains(" DROP PRIMARY KEY")
    }) {
        s.push_str("-- NOTE: a changed constraint is dropped and then added again. If the ADD fails on existing data, the script stops with the constraint dropped - fix the data or the definition and apply again (the object backup has the original).\n");
    }
    s.push_str(notes);
    for b in &plan.blocked {
        s.push_str(&match b.reason {
            Reason::NeedsRebuild => format!("-- NOT APPLIED: {} needs table re-creation\n", b.what),
            Reason::NotSupported => format!(
                "-- NOT APPLIED: {} is not supported by this database\n",
                b.what
            ),
        });
    }
    s.push('\n');
    s
}

/// 보관할 "실행한 스크립트" 글(영어 고정 머리 주석 + 보낸 문장들). 순수.
pub(crate) fn applied_script(
    target: &str,
    when: &str,
    applied: usize,
    total: usize,
    ok: bool,
    edited: bool,
    script: &str,
) -> String {
    let mut s = format!(
        "-- Nexa SQL table editor: {target} - applied {applied} of {total} statement(s) at {when}\n"
    );
    if !ok {
        s.push_str(
            "-- STOPPED: the last statement below failed; statements after it were not sent.\n",
        );
    }
    if edited {
        s.push_str(
            "-- Source: script edited in the preview window (not the generated statements).\n",
        );
    }
    s.push('\n');
    s.push_str(script);
    s
}

/// 미리보기에서 고친 스크립트 → 실행할 문장들. SQL Server = `GO` 줄로 나눈 배치(배치 안의 `;`·변수 선언을 지킨다) · 그 밖 =
/// 스크립트 엔진의 문장 분리. 주석·빈 줄뿐인 조각은 버린다.
pub(crate) fn edited_statements(d: nsql_ddl::Dialect, text: &str) -> Vec<String> {
    let has_sql = |s: &str| {
        s.lines()
            .map(str::trim)
            .any(|l| !l.is_empty() && !l.starts_with("--"))
    };
    let parts: Vec<String> = if d == nsql_ddl::Dialect::Mssql {
        let mut out = vec![String::new()];
        for line in text.lines() {
            if line.trim().eq_ignore_ascii_case("GO") {
                out.push(String::new());
            } else if let Some(cur) = out.last_mut() {
                cur.push_str(line);
                cur.push('\n');
            }
        }
        out
    } else {
        let core = match d {
            nsql_ddl::Dialect::Oracle => Dialect::Oracle,
            nsql_ddl::Dialect::Postgres => Dialect::Postgres,
            nsql_ddl::Dialect::Mysql => Dialect::Mysql,
            nsql_ddl::Dialect::Sqlite | nsql_ddl::Dialect::Mssql => Dialect::Sqlite,
        };
        crate::split_items(text, core)
    };
    parts
        .into_iter()
        .map(|p| p.trim().trim_end_matches(';').trim().to_string())
        .filter(|p| has_sql(p))
        .collect()
}

impl App {
    /// 활성 탭이 구조 편집기면 그 열쇠.
    pub(crate) fn tbledit_key(&self) -> Option<String> {
        self.editors
            .active_view()
            .filter(|k| k.starts_with(KEY_PREFIX) && self.tbledits.contains_key(*k))
            .map(str::to_string)
    }

    pub(crate) fn tbledit_active(&self) -> bool {
        self.tbledit_key().is_some()
    }

    /// 그 서버의 방언(접속된 세션에서 · 없으면 접속 명세 · 그것도 없으면 활성 세션).
    fn tbledit_dialect(&self, server: Option<&ConnectSpec>) -> Option<Dialect> {
        match server {
            Some(spec) => self
                .all_sess()
                .filter(|s| !s.closing && s.connected)
                .find(|s| {
                    s.spec
                        .as_ref()
                        .is_some_and(|have| crate::worker::same_server(have, spec))
                })
                .map(|s| s.dialect)
                .or(spec.dialect),
            None => Some(self.sess.dialect),
        }
    }

    fn tbledit_prod(server: Option<&ConnectSpec>, sess_prod: bool) -> bool {
        match server {
            Some(s) => s.env == Some(nsql_script::ConnEnv::Prod),
            None => sess_prod,
        }
    }

    /// 탭을 열고(있으면 그 탭으로) 상태를 만든다. 지원하지 않는 방언 = 상태줄 안내만.
    fn tbledit_open_tab(
        &mut self,
        kind: nsql_ddl::EditKind,
        schema: &str,
        name: &str,
        server: Option<ConnectSpec>,
        is_new: bool,
    ) -> Option<String> {
        if !self.settings.flag("tbledit.enabled") {
            self.sess.status = t(Msg::StTbeDisabled).into();
            self.redraw();
            return None;
        }
        let d = self
            .tbledit_dialect(server.as_ref())
            .and_then(tb_dialect)
            .filter(|d| nsql_ddl::caps(*d).edits(kind));
        let Some(d) = d else {
            self.sess.status = t(Msg::StTbeUnsupported).into();
            self.redraw();
            return None;
        };
        // 탭 열쇠의 종류 칸 — 테이블은 종전 열쇠 그대로(열려 있던 탭 · 시나리오와 맞물린다).
        let kind_tag = match kind {
            nsql_ddl::EditKind::Table => "",
            nsql_ddl::EditKind::Sequence => "seq/",
            nsql_ddl::EditKind::View => "view/",
        };
        let host = server
            .as_ref()
            .and_then(|s| s.host.clone())
            .unwrap_or_default();
        let key = if is_new {
            self.tbledit_seq += 1;
            format!("{KEY_PREFIX}new:{}", self.tbledit_seq)
        } else {
            format!("{KEY_PREFIX}{host}/{kind_tag}{schema}.{name}")
        };
        let title = tab_title(kind, is_new, name);
        if !self.editors.open_view_tab(&key, &title) && !self.tab_room() {
            return None;
        }
        if !self.tbledits.contains_key(&key) {
            let opened_db = self.exec_db(server.as_ref()).and_then(|(_, db)| db);
            // 실행 세션 = 지금 세션인가(SQL Server · 탭 기억은 지금 세션의 것만 심는다).
            let mine = self.sess.dialect == Dialect::Mssql
                && server.as_ref().is_none_or(|s| {
                    self.sess
                        .spec
                        .as_ref()
                        .is_some_and(|have| crate::worker::same_server(have, s))
                });
            let mut view = TableEditView::new(d, schema, name, is_new);
            view.set_kind(kind);
            let sess_prod = self
                .sess
                .spec
                .as_ref()
                .is_some_and(|s| s.env == Some(nsql_script::ConnEnv::Prod));
            let prod = Self::tbledit_prod(server.as_ref(), sess_prod);
            if prod && self.settings.get("tbledit.prod") == Some("deny") {
                view.set_read_only(Some(t(Msg::TbeProdDenied).to_string()));
            }
            // ★ 라이선스 안내 게이트(D-328): 라이선스가 없으면 **앱 실행마다 첫 열기 한 번** 안내를 보인다(막지 않는다) ·
            //   `license.gates` 설정과 무관(게이트를 꺼도 안내는 뜬다) → `entitled`가 아니라 검사 결과를 직접 본다.
            if !self.tbledit_notice_done
                && !self
                    .licensing
                    .check(nsql_license::Feature::ObjectEditor)
                    .is_allowed()
            {
                view.set_notice(true);
            }
            view.set_prefs(
                self.settings.flag("tbledit.fold_names"),
                self.settings.get("tbledit.add_row") == Some("after"),
                self.settings.get("tbledit.index_name").unwrap_or(""),
            );
            view.set_rebuild_on(self.settings.flag("tbledit.sqlite_rebuild"));
            self.tbledits.insert(
                key.clone(),
                TbTab {
                    view,
                    server,
                    pending: TbPending::None,
                    checks: Vec::new(),
                    col_deps: Vec::new(),
                    renamed_from: None,
                    db: opened_db.clone(),
                },
            );
            // ★ 이 탭은 연 때의 DB 를 기억한다(탭 작업 단위 ⑯ · `apply_tab_unit`) — 기억이 없으면 탭으로 돌아올 때 세션이
            //   연결 기본 DB 로 되돌아가, `USE` 로 옮긴 DB 의 표를 연 경우 읽은 DB 와 적용할 DB 가 갈린다(적용이 막힌다).
            if let Some(db) = opened_db.filter(|_| mine) {
                self.tab_unit
                    .insert((self.editors.active_id(), self.sess.id), db);
            }
        }
        self.set_focus(crate::Focus::Editor);
        self.layout();
        self.redraw();
        Some(key)
    }

    /// 설정이 바뀌었다 — 열려 있는 탭 전부에 이름 접기 · 새 행 자리를 다시 넣는다.
    pub(crate) fn tbledit_apply_prefs(&mut self) {
        let (fold, after) = (
            self.settings.flag("tbledit.fold_names"),
            self.settings.get("tbledit.add_row") == Some("after"),
        );
        let tpl = self
            .settings
            .get("tbledit.index_name")
            .unwrap_or("")
            .to_string();
        let rebuild = self.settings.flag("tbledit.sqlite_rebuild");
        for tab in self.tbledits.values_mut() {
            tab.view.set_prefs(fold, after, &tpl);
            tab.view.set_rebuild_on(rebuild);
        }
    }

    /// 탐색기 ▸ 구조 편집…(팔레트 `obj.edit_structure`도 여기로).
    pub(crate) fn tbledit_open(&mut self, schema: &str, name: &str, server: Option<ConnectSpec>) {
        self.tbledit_open_as(nsql_ddl::EditKind::Table, schema, name, server);
    }

    /// 탐색기 객체 종류로 연다(진입 자리 공용 · 구조 편집 대상이 아닌 종류는 아무 일도 없다).
    /// `db` = 객체가 속한 DB(빈 글 = 모름 · 탐색기 칸의 현재 DB 로 본다) — 실행 세션의 현재 DB 가 아니면 열지 않고 안내한다
    /// (SQL Server · 사용자 12-30): 구조를 읽는 곳과 변경을 적용하는 곳이 달라진다.
    pub(crate) fn tbledit_open_kind(
        &mut self,
        kind: nsql_catalog::ObjectKind,
        db: &str,
        schema: &str,
        name: &str,
        server: Option<ConnectSpec>,
    ) {
        if let Some(k) = edit_kind_of(kind).filter(|_| edit_entry(kind)) {
            if self.other_db_blocked("tbledit", &format!("{schema}.{name}"), db, server.as_ref()) {
                return;
            }
            self.tbledit_open_as(k, schema, name, server);
        }
    }

    /// 탐색기 Sequences 폴더 ▸ 새 시퀀스…
    pub(crate) fn tbledit_new_seq(&mut self, schema: &str, server: Option<ConnectSpec>) {
        self.tbledit_open_tab(nsql_ddl::EditKind::Sequence, schema, "", server, true);
    }

    fn tbledit_open_as(
        &mut self,
        kind: nsql_ddl::EditKind,
        schema: &str,
        name: &str,
        server: Option<ConnectSpec>,
    ) {
        let Some(key) = self.tbledit_open_tab(kind, schema, name, server, false) else {
            return;
        };
        let fresh = self
            .tbledits
            .get(&key)
            .is_some_and(|tab| !tab.view.loaded());
        if fresh {
            self.tbledit_request(&key, TbPending::Load, Vec::new());
        }
    }

    /// 탐색기 Tables 폴더 ▸ 새 테이블…
    pub(crate) fn tbledit_new(&mut self, schema: &str, server: Option<ConnectSpec>) {
        self.tbledit_open_tab(nsql_ddl::EditKind::Table, schema, "", server, true);
    }

    /// 서버에 구조(+ 검사 질의)를 청한다 — 답은 [`Self::tbledit_data`]로 온다.
    fn tbledit_request(&mut self, key: &str, why: TbPending, checks: Vec<nsql_ddl::RiskCheck>) {
        let Some(tab) = self.tbledits.get_mut(key) else {
            return;
        };
        tab.pending = why;
        tab.checks = checks.iter().map(|c| (c.kind, c.target.clone())).collect();
        let (schema, name) = (tab.view.orig().schema.clone(), tab.view.orig().name.clone());
        let server = tab.server.clone();
        let seq = tab.view.kind();
        self.explorer.request_table_edit(
            server.as_ref(),
            &schema,
            &name,
            checks.into_iter().map(|c| c.sql).collect(),
            seq,
        );
        self.tbledit_busy_sync(key);
    }

    /// 메타 세션의 답(탐색기 동작 `TableEditData`).
    pub(crate) fn tbledit_data(
        &mut self,
        schema: &str,
        table: &str,
        r: Result<TableEditData, String>,
        server: Option<&ConnectSpec>,
    ) {
        // 같은 테이블을 기다리는 탭(서버가 같거나 · 서버를 모르는 탭).
        let key = self.tbledits.iter().find_map(|(k, tab)| {
            let o = tab.view.orig();
            let same_server = match (&tab.server, server) {
                (Some(a), Some(b)) => crate::worker::same_server(a, b),
                _ => true,
            };
            (tab.pending != TbPending::None && o.schema == schema && o.name == table && same_server)
                .then(|| k.clone())
        });
        let Some(key) = key else {
            return;
        };
        let discard_on_failure = self.settings.get("tbledit.on_failure") == Some("discard");
        let Some(tab) = self.tbledits.get_mut(&key) else {
            return;
        };
        let why = std::mem::replace(&mut tab.pending, TbPending::None);
        let data = match r {
            Ok(d) => d,
            Err(e) => {
                // 새 이름으로 못 읽었다 = 고친 스크립트가 이름 변경을 뺐을 수 있다 → 옛 이름으로 한 번 더.
                if let Some(old) = tab.renamed_from.take() {
                    tab.view.rename_orig(&old);
                    self.tbledit_request(&key, why, Vec::new());
                    return;
                }
                let msg = tf(Msg::StTbeReadFailed, &[table, &e]);
                if why == TbPending::PreApply && self.tbledit_apply_key.as_deref() == Some(&key) {
                    // 확인을 못 했다 = 적용하지 않는다(미리보기 창에 까닭 · [적용]은 꺼진 채).
                    self.tbledit_apply_key = None;
                    self.sqlprev_apply = None;
                    self.sqlprev_win.apply_blocked(msg.clone());
                }
                self.sess.status = msg;
                self.tbledit_busy_sync(&key);
                self.redraw();
                return;
            }
        };
        tab.renamed_from = None;
        let kind = tab.view.kind();
        // 시퀀스(132 §5): 그릇은 같은 모델 — 이름 · 코멘트 · 속성 목록만 채운다(컬럼 · 제약 없음).
        let mut model = if kind == nsql_ddl::EditKind::Sequence {
            nsql_ddl::Table {
                schema: schema.to_string(),
                name: table.to_string(),
                comment: data.detail.comment.clone().unwrap_or_default(),
                ..nsql_ddl::Table::default()
            }
        } else {
            to_model(schema, table, &data)
        };
        model.options = options_model(tab.view.dialect(), kind, data.options.as_deref());
        // SQLite 재생성 원천(132 §8): 읽을 때마다 새로 넣는다(뷰 · 트리거 · 인덱스가 그사이 달라졌을 수 있다).
        tab.view.set_rebuild_src(data.rebuild_src.as_ref().map(|s| {
            nsql_ddl::rebuild::RebuildSource {
                create_sql: s.create_sql.clone(),
                indexes: s.indexes.clone(),
                triggers: s.triggers.clone(),
                views: s.views.clone(),
            }
        }));
        match why {
            TbPending::None => {}
            TbPending::Load | TbPending::Reload { ok: true } => {
                tab.view
                    .set_key_lock(data.key_extra.is_some(), locked_keys(&data));
                tab.view.set_key_reasons(lock_reasons(&data));
                let ix_complete =
                    data.index_extra.is_some() || tab.view.dialect() == nsql_ddl::Dialect::Sqlite;
                tab.view.set_index_lock(ix_complete, locked_indexes(&data));
                tab.view.set_index_comments(data.index_comment.is_some());
                tab.col_deps = data.col_deps.clone().unwrap_or_default();
                tab.view.set_col_lock(data.col_extra.unwrap_or_default());
                tab.view.load(model);
            }
            TbPending::Reload { ok: false } => {
                tab.view
                    .set_key_lock(data.key_extra.is_some(), locked_keys(&data));
                tab.view.set_key_reasons(lock_reasons(&data));
                let ix_complete =
                    data.index_extra.is_some() || tab.view.dialect() == nsql_ddl::Dialect::Sqlite;
                tab.view.set_index_lock(ix_complete, locked_indexes(&data));
                tab.view.set_index_comments(data.index_comment.is_some());
                tab.col_deps = data.col_deps.clone().unwrap_or_default();
                tab.view.set_col_lock(data.col_extra.unwrap_or_default());
                // 멈춘 뒤 남은 편집: 기본 = 남김(설정 `tbledit.on_failure = discard`면 서버에서 다시 읽은 것으로 덮는다).
                if discard_on_failure {
                    tab.view.load(model);
                } else {
                    tab.view.rebase(model);
                }
            }
            TbPending::PreApply => {
                // F-13: 열어 본 뒤 다른 세션이 구조를 바꿨으면 적용하지 않는다(사용자가 본 차이가 더는 맞지 않는다).
                if self.tbledit_apply_key.as_deref() != Some(&key) {
                    // 확인이 끝나기 전에 사용자가 미리보기 창을 닫았다 = 적용하지 않는다(답은 버린다).
                } else if model != *tab.view.orig() {
                    let msg = tf(Msg::StTbeChangedOnServer, &[table]);
                    self.sess.status = msg.clone();
                    self.tbledit_apply_key = None;
                    self.sqlprev_apply = None;
                    if self.sqlprev_win.apply_waiting() {
                        // 창이 떠 있다 — 까닭은 창의 안내 줄에(모달이라 본 창의 알림은 가려진다) · [적용]은 켜지 않는다.
                        self.sqlprev_win.apply_blocked(msg);
                    } else {
                        self.toasts.push(
                            crate::toast::ToastKind::Error,
                            t(Msg::TbeApplyTitle).to_string(),
                            msg,
                        );
                    }
                } else {
                    let prod = Self::tbledit_prod(tab.server.as_ref(), false);
                    let text = format!(
                        "{}{}",
                        preview_header(
                            table,
                            tab.view.plan(),
                            &tab.checks,
                            &data.counts,
                            prod,
                            &mssql_bound_notes(
                                tab.view.dialect(),
                                tab.view.orig(),
                                tab.view.edited(),
                                &tab.col_deps,
                            ),
                        ),
                        tab.view.script()
                    );
                    self.tbledit_apply_shown = Some(text.clone());
                    self.sess.status = tf(Msg::TbeApplyTitleFor, &[table]);
                    if self.sqlprev_win.apply_waiting() {
                        // 먼저 띄워 둔 창: 검사 결과가 든 글로 바꾸고 [적용]을 켠다.
                        self.sqlprev_win.apply_ready(text);
                    } else {
                        // 창이 아직 안 떴다(답이 먼저 왔다) — 준비된 채로 띄운다.
                        self.sqlprev_apply =
                            Some((tf(Msg::TbeApplyTitleFor, &[table]), text, true));
                    }
                }
            }
        }
        self.tbledit_title_sync(&key);
        self.tbledit_busy_sync(&key);
        self.redraw();
    }

    /// ★ 그 탭의 잠금을 지금 상태에서 **파생**해 뷰에 넣는다(사용자 11-28 "서버 반영 전까지 클릭이 되지 않게"). 따로 켜고 끄는
    /// 깃발이 아니라 매번 다시 계산하므로 풀리지 않는 잠금이 없다: 문장 실행 = 적용 열이 있고 그 세션이 실제로 도는 동안(백업
    /// 취소·문지기 거절로 남은 낡은 열은 잠그지 않는다) · 읽기 = 서버 답을 기다리는 동안(이때는 [새로 고침]이 출구다 — 재접속으로
    /// 답이 유실되면 다시 청한다). 사건을 넘기기 전 · 그리기 전 · 상태가 바뀐 자리에서 부른다.
    pub(crate) fn tbledit_busy_sync(&mut self, key: &str) {
        let running = self.tbledit_run.as_ref().and_then(|run| {
            let sid = run.sid;
            (run.key == key
                && (self.all_sess().any(|s| s.id == sid && s.busy) || self.objbk.is_some()))
            .then_some((run.next, run.stmts.len()))
        });
        let Some(tab) = self.tbledits.get_mut(key) else {
            return;
        };
        let (text, refresh_ok) = match (running, tab.pending) {
            (Some((n, m)), _) => (
                Some(tf(Msg::TbeBusyApplying, &[&n.to_string(), &m.to_string()])),
                false,
            ),
            (None, TbPending::None) => (None, false),
            (None, TbPending::PreApply) => (Some(t(Msg::StTbeChecking).to_string()), true),
            (None, TbPending::Load | TbPending::Reload { .. }) => {
                (Some(t(Msg::TbeBusyReading).to_string()), true)
            }
        };
        if tab.view.set_busy(text, refresh_ok) {
            self.redraw();
        }
    }

    /// 탭 제목·미저장 표식을 편집 상태에 맞춘다.
    fn tbledit_title_sync(&mut self, key: &str) {
        let Some(tab) = self.tbledits.get(key) else {
            return;
        };
        let name = &tab.view.edited().name;
        let title = tab_title(tab.view.kind(), tab.view.is_new() && name.is_empty(), name);
        self.editors.set_view_title(key, &title);
        self.editors.set_view_dirty(key, tab.view.is_dirty());
    }

    /// 화면 부품이 낸 동작을 거둔다(입력 처리 뒤).
    pub(crate) fn tbledit_actions(&mut self) {
        let Some(key) = self.tbledit_key() else {
            return;
        };
        let acts = match self.tbledits.get_mut(&key) {
            Some(tab) => tab.view.take_actions(),
            None => return,
        };
        for a in acts {
            match a {
                TbAction::Changed => self.tbledit_title_sync(&key),
                TbAction::OpenHistory(i) => {
                    let file = self
                        .tbledits
                        .get(&key)
                        .and_then(|tab| tab.view.history_file(i))
                        .map(std::path::PathBuf::from);
                    if let Some(f) = file {
                        self.open_file(&f);
                    }
                }
                TbAction::NoticeAck => {
                    self.tbledit_notice_done = true;
                    for tab in self.tbledits.values_mut() {
                        tab.view.set_notice(false);
                    }
                }
                TbAction::OpenLicense => self.open_license = true,
                // 뷰의 [정의 열기](132 §6 · D-586 a): 정의 SQL은 소스 탭이 고친다 — 그 탭을 연다.
                TbAction::OpenSource => {
                    if let Some(tab) = self.tbledits.get(&key) {
                        let o = nsql_catalog::ObjectInfo {
                            db: String::new(),
                            schema: tab.view.orig().schema.clone(),
                            name: tab.view.orig().name.clone(),
                            kind: nsql_catalog::ObjectKind::View,
                            status: String::new(),
                            modified: String::new(),
                            extra: String::new(),
                        };
                        let server = tab.server.clone();
                        if !self.explorer.open_source_for(server.as_ref(), &o) {
                            self.explorer.open_source_of(&o);
                        }
                    }
                }
                TbAction::Refresh => self.tbledit_request(&key, TbPending::Load, Vec::new()),
                TbAction::Apply => self.tbledit_apply_request(&key),
            }
        }
    }

    /// [적용…] — 새 테이블은 바로 미리보기 · 기존 테이블은 서버 재확인 + 위험 검사 뒤.
    fn tbledit_apply_request(&mut self, key: &str) {
        // 앞선 적용이 아직 도는가: 그 세션이 실행 중이거나 객체 백업이 진행 중일 때만 "적용 중"이다 — 백업 취소·문지기 거절로
        // 문장이 끝내 나가지 않은 낡은 상태는 여기서 걷는다(다음 적용을 영영 막지 않게).
        if let Some(run) = &self.tbledit_run {
            let sid = run.sid;
            if self.all_sess().any(|s| s.id == sid && s.busy) || self.objbk.is_some() {
                self.sess.status = t(Msg::StTbeBusy).into();
                return;
            }
            self.tbledit_run = None;
        }
        let Some(tab) = self.tbledits.get(key) else {
            return;
        };
        if !tab.view.can_apply() {
            return;
        }
        if tab.view.is_new() {
            let name = tab.view.edited().name.clone();
            let prod = Self::tbledit_prod(tab.server.as_ref(), false);
            let text = format!(
                "{}{}",
                preview_header(
                    &name,
                    tab.view.plan(),
                    &[],
                    &[],
                    prod,
                    &mssql_bound_notes(
                        tab.view.dialect(),
                        tab.view.orig(),
                        tab.view.edited(),
                        &tab.col_deps,
                    ),
                ),
                tab.view.script()
            );
            self.tbledit_apply_key = Some(key.to_string());
            self.tbledit_apply_shown = Some(text.clone());
            self.sqlprev_apply = Some((tf(Msg::TbeApplyTitleFor, &[&name]), text, true));
            return;
        }
        let d = tab.view.dialect();
        let orig = tab.view.orig().clone();
        // 위험 검사 질의: 기본 켬 · 설정으로 끌 수 있지만 **운영 접속은 늘 켬**(D-326) · 서버 재확인(F-13)은 어느 쪽이든 한다.
        let prod = Self::tbledit_prod(
            tab.server.as_ref(),
            self.sess
                .spec
                .as_ref()
                .is_some_and(|s| s.env == Some(nsql_script::ConnEnv::Prod)),
        );
        // 시퀀스는 세어 볼 행이 없다 — 위험(다시 잡기 · 최댓값 내리기)은 문장의 등급으로만 보인다.
        let is_table = tab.view.kind() == nsql_ddl::EditKind::Table;
        let is_view = tab.view.kind() == nsql_ddl::EditKind::View;
        let risk_on = prod || self.settings.flag("tbledit.risk_check");
        let checks = if is_table && risk_on {
            nsql_ddl::risk_checks(d, &orig, &nsql_ddl::diff(&orig, tab.view.edited()))
        } else if is_view && risk_on {
            // 뷰 이름 변경: 이 뷰에 기대는 객체 수(132 §6 · T-525 12-08) — 같은 검사 통로 · 같은 설정.
            nsql_ddl::view_rename_checks(d, &orig, tab.view.edited())
        } else {
            Vec::new()
        };
        // ★ 미리보기 창을 **먼저** 띄운다(사용자 11-28 "적용을 누르면 딜레이"): 서버 재확인 + 위험 검사 왕복(실서버 약 0.7~0.9초)을
        //   기다리지 않고 스크립트를 보여 주고, [적용]은 확인이 끝나야 켠다(안전 장치는 그대로 · 답 = `tbledit_data`의 PreApply).
        let name = tab.view.edited().name.clone();
        let text = format!(
            "{}{}",
            preview_header(
                &name,
                tab.view.plan(),
                &[],
                &[],
                prod,
                &mssql_bound_notes(
                    tab.view.dialect(),
                    tab.view.orig(),
                    tab.view.edited(),
                    &tab.col_deps,
                ),
            ),
            tab.view.script()
        );
        self.tbledit_apply_key = Some(key.to_string());
        self.tbledit_apply_shown = None;
        self.sqlprev_apply = Some((tf(Msg::TbeApplyTitleFor, &[&name]), text, false));
        self.sess.status = t(Msg::StTbeChecking).into();
        self.tbledit_request(key, TbPending::PreApply, checks);
        self.redraw();
    }

    /// 미리보기 창의 [적용](또는 시험 명령) — 그 서버의 세션으로 첫 문장을 보낸다.
    pub(crate) fn tbledit_apply_go(&mut self) {
        self.tbledit_apply_text(None);
    }

    /// 미리보기 창의 [적용] — `shown` = 창에 남아 있던 글. 사용자가 미리보기를 고쳤으면(생성한 글과 다르면) **고친 글 그대로**
    /// 문장으로 나눠 실행한다(D-317 "본 스크립트가 곧 실행되는 스크립트") · 그대로면 생성한 문장 목록.
    pub(crate) fn tbledit_apply_text(&mut self, shown: Option<String>) {
        let Some(key) = self.tbledit_apply_key.take() else {
            return;
        };
        let Some(tab) = self.tbledits.get(&key) else {
            return;
        };
        if !tab.view.can_apply() || self.tbledit_run.is_some() {
            return;
        }
        let generated: Vec<String> = tab
            .view
            .plan()
            .stmts
            .iter()
            .map(|s| s.sql.clone())
            .collect();
        let d = tab.view.dialect();
        let rebuild = tab
            .view
            .rebuild()
            .map(|p| nsql_run::rebuild::RebuildScript {
                table: p.table.clone(),
                temp: p.temp.clone(),
                drop_views: p.drop_views.clone(),
                create: p.create.clone(),
                copy: p.copy.clone(),
                drop: p.drop.clone(),
                rename: p.rename.clone(),
                recreate: p.recreate.clone(),
                view_checks: p.view_checks.clone(),
                final_rename: p.final_rename.clone(),
                final_table: p.final_table.clone(),
            });
        let offered = self.tbledit_apply_shown.take();
        let (stmts, edited, edited_src) = match (shown, offered) {
            (Some(now), Some(was)) if now.trim() != was.trim() => {
                // ★ 재생성은 생성한 그대로만(132 §8): 검증 단계(행 수 · 외래 키 · 뷰)가 문장의 꼴에 묶여 있어, 고친 글을 문장으로
                //   나눠 보내면 그 보호가 사라진다 → 아무것도 보내지 않고 알린다.
                if rebuild.is_some() {
                    let msg = t(nsql_i18n::area::Tbe2Msg::RebuildEdited.msg()).to_string();
                    self.toasts.push(
                        crate::toast::ToastKind::Error,
                        t(Msg::TbeApplyTitle).to_string(),
                        msg.clone(),
                    );
                    self.sess.status = msg;
                    self.redraw();
                    return;
                }
                (edited_statements(d, &now), true, Some(now))
            }
            _ => (generated, false, None),
        };
        if stmts.is_empty() {
            self.sess.status = t(Msg::TbeNoChanges).into();
            self.redraw();
            return;
        }
        let sid = match tab.server.as_ref() {
            Some(spec) => self
                .all_sess()
                .filter(|s| !s.closing && s.connected)
                .find(|s| {
                    s.spec
                        .as_ref()
                        .is_some_and(|have| crate::worker::same_server(have, spec))
                })
                .map(|s| s.id),
            None => Some(self.sess.id),
        };
        let Some(sid) = sid else {
            self.sess.status = t(Msg::DropNoSession).into();
            self.redraw();
            return;
        };
        // ★ 탭을 연 뒤 세션의 DB 가 바뀌었으면 적용하지 않는다(SQL Server · `TbTab::db`).
        let (opened_db, server) = (tab.db.clone().unwrap_or_default(), tab.server.clone());
        if !opened_db.is_empty()
            && self.other_db_blocked("tbledit-apply", &key, &opened_db, server.as_ref())
        {
            return;
        }
        if let Some(script) = rebuild {
            // 실행기에 통째로(문지기 증표 → `Sess::submit` · 막혔으면 아무것도 보내지 않는다).
            let total = stmts.len();
            let shown_script = nsql_ddl::script(
                d,
                &stmts
                    .iter()
                    .map(|sql| nsql_ddl::Stmt {
                        sql: sql.clone(),
                        risk: Risk::Safe,
                    })
                    .collect::<Vec<_>>(),
            );
            let sent = self
                .with_sess(sid, |a| {
                    let Some(pass) = a.gate_pass() else {
                        return false;
                    };
                    a.log_win.push(nsql_log::LogEntry::new(
                        nsql_log::LogKind::Send,
                        shown_script.clone(),
                    ));
                    a.sess.aux += 1;
                    a.sess.status = t(Msg::StRunning).into();
                    a.sess.submit(pass, crate::worker::Cmd::Rebuild { script });
                    true
                })
                .unwrap_or(false);
            if sent {
                self.tbledit_run = Some(TbRun {
                    key: key.clone(),
                    sid,
                    stmts,
                    next: total,
                    edited: false,
                    edited_src: None,
                    rebuild: true,
                });
            }
            self.tbledit_busy_sync(&key);
            self.redraw();
            return;
        }
        self.tbledit_run = Some(TbRun {
            key,
            sid,
            stmts,
            next: 0,
            edited,
            edited_src,
            rebuild: false,
        });
        self.tbledit_send_next(true);
    }

    /// `Cmd::Rebuild`의 답(132 §8) — 커밋이면 기록하고 서버에서 다시 읽는다 · 아니면 원본 그대로라고 알리고 편집을 남긴다.
    pub(crate) fn tbledit_rebuild_done(
        &mut self,
        sid: u64,
        rep: &nsql_run::rebuild::RebuildReport,
    ) {
        if !self
            .tbledit_run
            .as_ref()
            .is_some_and(|r| r.rebuild && r.sid == sid)
        {
            return;
        }
        let Some(run) = self.tbledit_run.take() else {
            return;
        };
        let view = self
            .tbledits
            .get(&run.key)
            .is_some_and(|tab| tab.view.kind() == nsql_ddl::EditKind::View);
        let msg = rebuild_report_text(rep, view);
        self.log_win.push(nsql_log::LogEntry::new(
            if rep.committed {
                nsql_log::LogKind::Info
            } else {
                nsql_log::LogKind::Error
            },
            msg.clone(),
        ));
        let total = run.stmts.len();
        self.tbledit_finish(run, rep.committed, total, total, Some(msg));
    }

    /// 다음 문장을 보낸다. `first` = 미리보기 창의 확인이 곧 운영 2단 확인이다(그 뒤 문장은 같은 확인 아래) · 객체 백업은 첫
    /// 문장에서만(같은 테이블을 문장마다 다시 백업하지 않는다).
    fn tbledit_send_next(&mut self, first: bool) {
        let Some(run) = self.tbledit_run.as_mut() else {
            return;
        };
        let Some(sql) = run.stmts.get(run.next).cloned() else {
            return;
        };
        run.next += 1;
        let sid = run.sid;
        let sent = self
            .with_sess(sid, |a| {
                if !a.gate_open() {
                    return false;
                }
                a.prod_confirmed_once = true;
                a.hold_skip_once = true;
                if !first {
                    a.objbk_skip_once = true;
                }
                a.run_text_whole(sql);
                a.prod_confirmed_once = false;
                a.hold_skip_once = false;
                a.objbk_skip_once = false;
                true
            })
            .unwrap_or(false);
        let key = self.tbledit_run.as_ref().map(|r| r.key.clone());
        if !sent {
            // 문지기가 막았다(그 세션이 다른 일을 하는 중) — 아무것도 보내지 않았다.
            self.tbledit_run = None;
        }
        if let Some(key) = key {
            self.tbledit_busy_sync(&key);
        }
        self.redraw();
    }

    /// 그 세션의 실행 하나가 끝났다(`ok` = 오류 없음) — 다음 문장 또는 마무리.
    pub(crate) fn tbledit_run_done(&mut self, sid: u64, ok: bool) {
        let Some(run) = self.tbledit_run.as_ref() else {
            return;
        };
        // 재생성은 실행기가 통째로 돈다 — 답은 `tbledit_rebuild_done`으로 온다(여기서 문장을 세지 않는다).
        if run.sid != sid || run.rebuild {
            return;
        }
        let (total, sent) = (run.stmts.len(), run.next);
        if ok && sent < total {
            self.tbledit_send_next(false);
            return;
        }
        let Some(run) = self.tbledit_run.take() else {
            return;
        };
        self.tbledit_finish(run, ok, sent, total, None);
    }

    /// 적용의 마무리(문장 열 · 재생성 공용): 안내 · 실행한 스크립트 보관 · 기록 한 줄 · 서버에서 다시 읽기.
    /// `text` = 재생성의 결과 글(있으면 안내 · 기록에 그 글을 쓴다 · 실패 = 전부 되돌렸으므로 적용 수 0).
    fn tbledit_finish(
        &mut self,
        run: TbRun,
        ok: bool,
        sent: usize,
        total: usize,
        text: Option<String>,
    ) {
        let applied = match (ok, text.is_some()) {
            (true, _) => sent,
            (false, true) => 0,
            (false, false) => sent.saturating_sub(1),
        };
        let (n, m) = (applied.to_string(), total.to_string());
        if ok {
            self.tbledit_note = Some(
                text.clone()
                    .unwrap_or_else(|| tf(Msg::StTbeApplied, &[&n, &m])),
            );
        } else {
            let msg = text
                .clone()
                .unwrap_or_else(|| tf(Msg::StTbeApplyStopped, &[&n, &m]));
            self.tbledit_note = Some(msg.clone());
            self.toasts.push(
                crate::toast::ToastKind::Error,
                t(Msg::TbeApplyTitle).to_string(),
                msg,
            );
        }
        // ★ 실행한 스크립트 보관(119 F-9 ④ · F-15): 객체 백업 폴더에 `…_applied.sql` + 탭의 기록 섹션 한 줄(보낸 문장 전부 ·
        //   머리 주석에 적용 수 — 멈춘 실행이면 마지막 문장이 실패한 것이다).
        let now = nsql_log::now_local();
        let profile = self
            .all_sess()
            .find(|s| s.id == run.sid)
            .map(|s| s.profile.clone())
            .unwrap_or_default();
        if let Some(tab) = self.tbledits.get_mut(&run.key) {
            let d = tab.view.dialect();
            let (schema, table) = (
                tab.view.orig().schema.clone(),
                tab.view.edited().name.clone(),
            );
            let sent_stmts: Vec<nsql_ddl::Stmt> = run
                .stmts
                .iter()
                .take(sent)
                .map(|sql| nsql_ddl::Stmt {
                    sql: sql.clone(),
                    risk: Risk::Safe,
                })
                .collect();
            let body = applied_script(
                &format!("{schema}.{table}"),
                &now.stamp(),
                applied,
                total,
                ok,
                run.edited,
                &applied_body(
                    run.edited_src.as_deref(),
                    sent,
                    total,
                    &nsql_ddl::script(d, &sent_stmts),
                ),
            );
            let file = crate::backups::objects_dir()
                .ok_or_else(|| "no config dir".to_string())
                .and_then(|dir| {
                    crate::backups::write_applied_in(
                        &dir,
                        &profile,
                        &schema,
                        &table,
                        &crate::backups::stamp17(&now),
                        &body,
                    )
                });
            let file = match file {
                Ok(f) => f.display().to_string(),
                Err(e) => {
                    eprintln!("[tbledit] applied script not saved: {e}");
                    String::new()
                }
            };
            tab.view.push_history(
                now.stamp(),
                match (&text, ok) {
                    (Some(s), _) => s.clone(),
                    (None, true) => tf(Msg::StTbeApplied, &[&n, &m]),
                    (None, false) => tf(Msg::TbeHistStopped, &[&n, &m]),
                },
                file,
            );
        }
        // 새 테이블이 만들어졌으면 이제부터 그 이름의 기존 테이블이다.
        if let Some(tab) = self.tbledits.get_mut(&run.key) {
            if tab.view.is_new() && applied > 0 {
                tab.view.created();
            }
            if !tab.view.is_new() {
                // ★ 고친 스크립트로 성공했으면 화면의 편집을 버리고 **서버 상태로 다시 읽는다**(사용자 11-28 실기 · 확정):
                //   사용자가 스크립트를 어떻게 고쳤는지(이름을 바꿨는지 · 일부를 미뤘는지) 알 수 없어, 남겨 두면 원치 않는 변경이
                //   다음 적용에 딸려 나간다(COL2를 COL3으로 고쳐 적용했더니 COL2가 "추가할 것"으로 남던 것). 고친 순간부터 기준은
                //   화면이 아니라 그 스크립트다. 오류로 멈춘 경우만 남은 편집을 지킨다(`tbledit.on_failure`).
                // ★ 이름을 바꾼 계획이 끝까지 성공했으면 **새 이름으로** 읽는다(12-06 · 종전 = 옛 이름으로 읽어 "찾지 못함" →
                //   적용이 끝났는데도 미저장으로 남았다 · 테이블 · 시퀀스 · 뷰 공통). 옛 이름은 한 번의 되읽기용으로 둔다.
                let (old, new) = (
                    tab.view.orig().name.clone(),
                    tab.view.edited().name.trim().to_string(),
                );
                if ok && !new.is_empty() && new != old {
                    tab.view.rename_orig(&new);
                    tab.renamed_from = Some(old);
                }
                self.tbledit_request(&run.key, TbPending::Reload { ok }, Vec::new());
            }
        }
        self.tbledit_busy_sync(&run.key);
        self.redraw();
    }

    /// 활성 편집기 탭에 사건을 넘기고 동작을 거둔다.
    pub(crate) fn tbledit_event(&mut self, ev: &InputEvent) {
        let Some(key) = self.tbledit_key() else {
            return;
        };
        // ★ 오류 경계(D-329): 편집기 안의 패닉이 메인 편집기까지 끌고 가지 않게 — 잡히면 그 탭의 상태를 통째로 버린다.
        //   (Release가 `panic = "abort"`인 동안은 Debug에서만 효과가 있다 · 전역 전환은 크기 실측 뒤 결정.)
        self.tbledit_busy_sync(&key);
        let shift = self.shift;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.tbledits.get_mut(&key).is_some_and(|tab| {
                tab.view.set_shift(shift);
                tab.view.on_event(ev)
            })
        }));
        let redraw = match r {
            Ok(v) => v,
            Err(p) => {
                self.tbledit_crashed(&key, &panic_text(p.as_ref()));
                return;
            }
        };
        self.tbledit_actions();
        if redraw {
            self.redraw();
        }
    }

    /// 편집기 탭 하나가 패닉으로 죽었다 — 상태 폐기 · 탭 닫기 · 안내(다른 탭·세션·결과는 그대로).
    pub(crate) fn tbledit_crashed(&mut self, key: &str, what: &str) {
        eprintln!("[tbledit] panic in table editor tab {key} - tab state dropped");
        // ★ 보고 파일(119 §5-4 ①-a · T-525): 설정 폴더 `crash/objedit-<시각>.txt`에 오류 글 + 그때의 편집 상태 덤프를 남긴다.
        //   덤프도 죽을 수 있어 경계 안에서 뜬다 · 쓰기 실패는 안내만(탭 닫기는 그대로 간다).
        let state = self.tbledits.get(key).map(|tab| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tab.view.dump()))
                .unwrap_or_else(|_| "(state dump failed)\n".to_string())
        });
        let report = nsql_settings::config_dir().and_then(|dir| {
            let now = nsql_log::now_local();
            write_crash_report_in(
                &dir.join("crash"),
                &crate::backups::stamp17(&now),
                &crash_report(&now.stamp(), key, what, state.as_deref().unwrap_or("")),
            )
            .map_err(|e| eprintln!("[tbledit] crash report not saved: {e}"))
            .ok()
        });
        self.tbledits.remove(key);
        if self.tbledit_run.as_ref().is_some_and(|r| r.key == key) {
            self.tbledit_run = None;
        }
        self.editors.close_view_tabs(key);
        match report {
            Some(f) => self.toasts.push_button(
                crate::toast::ToastKind::Error,
                t(Msg::TbeApplyTitle).to_string(),
                t(Msg::TbeCrashed).to_string(),
                t(Msg::TbeCrashReport).to_string(),
                &format!("tbreport:{}", f.display()),
            ),
            None => self.toasts.push(
                crate::toast::ToastKind::Error,
                t(Msg::TbeApplyTitle).to_string(),
                t(Msg::TbeCrashed).to_string(),
            ),
        }
        self.sync_grid_tab();
        self.redraw();
    }

    /// 입력 책임 연쇄의 한 고리(비교 탭과 같은 규칙): 포인터 = 뷰 영역 안이거나 팝업이 열려 있을 때 · 키 = 편집기 포커스일 때.
    pub(crate) fn route_tbledit(&mut self, ev: InputEvent, is_mouse: bool) -> bool {
        let Some(key) = self.tbledit_key() else {
            return false;
        };
        let cur = Point {
            x: self.cursor.0,
            y: self.cursor.1,
        };
        let in_view = self.editors.editor_bounds().contains(cur);
        let pointer =
            is_mouse || matches!(ev, InputEvent::Wheel { .. } | InputEvent::HWheel { .. });
        let popup = self
            .tbledits
            .get(&key)
            .is_some_and(|tab| tab.view.popup_open());
        if pointer && (in_view || popup) {
            if matches!(
                ev,
                InputEvent::MouseDown { .. } | InputEvent::RightDown { .. }
            ) {
                self.set_focus(crate::Focus::Editor);
            }
            self.tbledit_event(&ev);
            return true;
        }
        if !pointer && self.focus == crate::Focus::Editor {
            self.tbledit_event(&ev);
            return true;
        }
        false
    }

    /// IME 조합이 시작될 때 고른 칸의 편집을 연다(한글 바꿔 쓰기 · 뷰의 `ime_begin`) — 이어지는 조합·확정은 그 편집 상자로 간다.
    pub(crate) fn tbledit_ime_begin(&mut self) {
        let Some(key) = self.tbledit_key() else {
            return;
        };
        self.tbledit_busy_sync(&key);
        if let Some(tab) = self.tbledits.get_mut(&key) {
            tab.view.ime_begin();
        }
    }

    /// 클립보드·IME 대상 상자(셀 편집 상자 또는 DDL 미리보기).
    pub(crate) fn tbledit_textbox(&mut self) -> Option<&mut TextBox> {
        let key = self.tbledit_key()?;
        self.tbledits
            .get_mut(&key)
            .map(|tab| tab.view.textbox_mut())
    }

    /// 라이선스 안내의 남은 초 표시를 움직인다(안내가 떠 있는 동안만 0.25초마다 다시 그린다 · 그 밖에는 깨우지 않는다).
    pub(crate) fn tbledit_tick(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        let key = self.tbledit_key()?;
        let left = self.tbledits.get(&key)?.view.notice_left()?;
        self.redraw();
        (left > 0).then(|| now + std::time::Duration::from_millis(250))
    }

    /// 닫힌 탭의 상태를 버린다(탭 전환·닫기 뒤 · 닫기 = 즉시 전부 해제 D-323).
    pub(crate) fn tbledit_sync(&mut self) {
        // 그리기 중 패닉(경계가 잡아 표식만 남겼다) → 여기서 탭을 걷는다.
        if let Some((key, what)) = self.tbledit_panicked.take() {
            self.tbledit_crashed(&key, &what);
        }
        if self.tbledits.is_empty() {
            return;
        }
        let dead: Vec<String> = self
            .tbledits
            .keys()
            .filter(|k| !self.editors.has_view_key(k))
            .cloned()
            .collect();
        for k in dead {
            self.tbledits.remove(&k);
        }
        let focused = self.focus == crate::Focus::Editor;
        if let Some(key) = self.tbledit_key() {
            if let Some(tab) = self.tbledits.get_mut(&key) {
                tab.view.set_focused(focused);
            }
        }
    }

    /// 기동 명령(헤드리스 판정 · 자체 시험) — 맞는 명령이면 true.
    ///
    /// `tbledit.open:<스키마.테이블>` · `tbledit.new:<스키마>` · `tbledit.section:<columns|keys|indexes>` · `tbledit.add` ·
    /// `tbledit.set:<행>:<열>=<글>` · `tbledit.toggle:<행>:<열>` · `tbledit.edit:<행>:<열>`(편집 열기) · `tbledit.remove:<행>` · `tbledit.move:<행>:<±1>` ·
    /// `tbledit.name:<글>` · `tbledit.comment:<글>` · `tbledit.revert` · `tbledit.undo` · `tbledit.redo` · `tbledit.refresh` · `tbledit.apply`(미리보기까지) ·
    /// `tbledit.apply_now`(미리보기 없이 실행 = 시험 전용 길) · `tbledit.apply_script:<파일>`(고친 미리보기 글로 적용) · `tbledit.notice_ok`(라이선스 안내 확인 · 3초 뒤에만) · `tbledit.dump:<파일>`.
    pub(crate) fn tbledit_cmd(&mut self, id: &str) -> bool {
        let Some(rest) = id.strip_prefix("tbledit.") else {
            return false;
        };
        if let Some(target) = rest.strip_prefix("open:") {
            let (schema, name) = target.split_once('.').unwrap_or(("", target));
            self.tbledit_open(schema, name, None);
            return true;
        }
        if let Some(schema) = rest.strip_prefix("new:") {
            self.tbledit_new(schema, None);
            return true;
        }
        if let Some(target) = rest.strip_prefix("open_seq:") {
            let (schema, name) = target.split_once('.').unwrap_or(("", target));
            self.tbledit_open_as(nsql_ddl::EditKind::Sequence, schema, name, None);
            return true;
        }
        if let Some(target) = rest.strip_prefix("open_view:") {
            let (schema, name) = target.split_once('.').unwrap_or(("", target));
            self.tbledit_open_as(nsql_ddl::EditKind::View, schema, name, None);
            return true;
        }
        if let Some(schema) = rest.strip_prefix("new_seq:") {
            self.tbledit_new_seq(schema, None);
            return true;
        }
        let Some(key) = self.tbledit_key() else {
            return true;
        };
        self.tbledit_busy_sync(&key);
        if let Some(path) = rest.strip_prefix("dump:") {
            let text = self
                .tbledits
                .get(&key)
                .map(|tab| tab.view.dump())
                .unwrap_or_default();
            let _ = std::fs::write(path, text);
            return true;
        }
        match rest {
            // 판정용: 다음 그리기에서 편집기가 패닉 → 오류 경계가 그 탭만 걷는지. Debug 빌드이거나 환경 변수
            // `NSQL_TEST_HOOKS`가 있을 때만(Release에서 경계 동작을 확인하는 길 · 평소 설치본에서는 무시된다).
            "test_panic"
                if cfg!(debug_assertions) || std::env::var_os("NSQL_TEST_HOOKS").is_some() =>
            {
                if let Some(tab) = self.tbledits.get_mut(&key) {
                    tab.view.arm_test_panic();
                }
                self.redraw();
                return true;
            }
            // 라이선스 안내의 [확인] — 화면 버튼과 같은 규칙(3초가 지나야 받아들인다).
            "notice_ok" => {
                if let Some(tab) = self.tbledits.get_mut(&key) {
                    tab.view.notice_ok();
                }
                self.tbledit_actions();
                self.redraw();
                return true;
            }
            "apply" => {
                self.tbledit_apply_request(&key);
                return true;
            }
            "apply_now" => {
                self.tbledit_apply_key = Some(key);
                self.tbledit_apply_go();
                return true;
            }
            _ if rest.starts_with("apply_script:") => {
                // 판정용: 미리보기 창에서 스크립트를 고친 뒤 [적용]을 누른 것과 같은 길(파일의 글 = 고친 글).
                let edited =
                    std::fs::read_to_string(&rest["apply_script:".len()..]).unwrap_or_default();
                let shown = self.tbledits.get(&key).map(|tab| tab.view.script());
                self.tbledit_apply_key = Some(key);
                self.tbledit_apply_shown = shown;
                self.tbledit_apply_text(Some(edited));
                return true;
            }
            "refresh" => {
                self.tbledit_request(&key, TbPending::Load, Vec::new());
                return true;
            }
            _ => {}
        }
        let nums = |s: &str| -> Option<(usize, usize)> {
            let (a, b) = s.split_once(':')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        };
        if let Some(tab) = self.tbledits.get_mut(&key) {
            let v = &mut tab.view;
            if let Some(s) = rest.strip_prefix("section:") {
                if let Some(sec) = Section::from_id(s) {
                    v.set_section(sec);
                }
            } else if rest == "add" {
                v.add_row();
            } else if rest == "new_index" {
                // 컬럼 섹션에서 고른 컬럼으로 새 인덱스([인덱스 추가] 버튼과 같은 길).
                v.new_index_from_column();
            } else if rest == "revert" {
                v.revert();
            } else if rest == "undo" {
                v.undo();
            } else if rest == "redo" {
                v.redo();
            } else if let Some(s) = rest.strip_prefix("set:") {
                if let Some((pos, text)) = s.split_once('=') {
                    if let Some((r, c)) = nums(pos) {
                        v.set_cell(r, c, text);
                    }
                }
            } else if let Some(s) = rest.strip_prefix("edit:") {
                if let Some((r, c)) = nums(s) {
                    v.edit_cell(r, c);
                }
            } else if let Some(s) = rest.strip_prefix("toggle:") {
                if let Some((r, c)) = nums(s) {
                    v.toggle(r, c);
                }
            } else if let Some(s) = rest.strip_prefix("remove:") {
                if let Ok(r) = s.parse() {
                    v.remove_row(r);
                }
            } else if let Some(s) = rest.strip_prefix("move:") {
                if let Some((r, d)) = s.split_once(':') {
                    if let (Ok(r), Ok(d)) = (r.parse(), d.parse()) {
                        v.move_row(r, d);
                    }
                }
            } else if let Some(s) = rest.strip_prefix("name:") {
                v.set_table_name(s);
            } else if let Some(s) = rest.strip_prefix("comment:") {
                v.set_table_comment(s);
            }
        }
        self.tbledit_actions();
        self.redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsql_catalog::{ColumnInfo, IndexDef, KeyDef, TableDetail};

    /// 진입 판정(132 §3-1): 종류 사상은 테이블 · 뷰 · 시퀀스 셋뿐이고 셋 다 진입이 열려 있다.
    /// 뷰 · 시퀀스 노드에서 **테이블** 구조 편집기가 열리던 결함(12-06)의 회귀 시험 — 종류는 `edit_kind_of`가 가른다.
    #[test]
    fn edit_entry_follows_opened_kinds() {
        use nsql_catalog::ObjectKind as K;
        assert_eq!(edit_kind_of(K::Table), Some(nsql_ddl::EditKind::Table));
        assert_eq!(edit_kind_of(K::View), Some(nsql_ddl::EditKind::View));
        assert_eq!(
            edit_kind_of(K::Sequence),
            Some(nsql_ddl::EditKind::Sequence)
        );
        for k in [
            K::MaterializedView,
            K::Procedure,
            K::Function,
            K::Package,
            K::Trigger,
            K::Index,
            K::Synonym,
            K::ExternalTable,
            K::ForeignTable,
        ] {
            assert_eq!(edit_kind_of(k), None, "{k:?}");
            assert!(!edit_entry(k), "{k:?}");
        }
        assert!(edit_entry(K::Table));
        assert!(edit_entry(K::View));
        assert!(edit_entry(K::Sequence));
    }

    /// 읽은 옵션 → 모델: 능력표의 열쇠 전부 · 표 순서 · 모르는 열쇠는 버림 · 못 읽었으면 빈 목록(= 섹션 잠금).
    #[test]
    fn options_model_follows_caps() {
        let read = vec![
            ("row_format".to_string(), "DYNAMIC".to_string()),
            ("engine".to_string(), " InnoDB ".to_string()),
            ("bogus".to_string(), "x".to_string()),
        ];
        let m = options_model(
            nsql_ddl::Dialect::Mysql,
            nsql_ddl::EditKind::Table,
            Some(&read),
        );
        let keys: Vec<_> = m.iter().map(|o| o.key.id()).collect();
        assert_eq!(
            keys,
            [
                "engine",
                "row_format",
                "default_charset",
                "default_collation",
                "auto_increment",
                "partition_by"
            ]
        );
        assert_eq!(m[0].value, "InnoDB");
        assert_eq!(m[2].value, "");
        assert!(
            options_model(nsql_ddl::Dialect::Mysql, nsql_ddl::EditKind::Table, None).is_empty()
        );
        // 시퀀스는 시퀀스 표를 쓴다 · MySQL에는 시퀀스가 없다.
        let seq = vec![("increment".to_string(), "5".to_string())];
        let m = options_model(
            nsql_ddl::Dialect::Postgres,
            nsql_ddl::EditKind::Sequence,
            Some(&seq),
        );
        assert_eq!(m[0].key.id(), "data_type");
        assert_eq!(m[1].value, "5");
        assert!(options_model(
            nsql_ddl::Dialect::Mysql,
            nsql_ddl::EditKind::Sequence,
            Some(&seq)
        )
        .is_empty());
    }

    /// 종류별 섹션: 테이블 = 컬럼 · 키 · 인덱스 · 옵션 · 기록 · 없는 섹션으로는 가지 않는다.
    #[test]
    fn sections_follow_kind() {
        use crate::tbledit_view::Section as S;
        assert_eq!(
            S::of(nsql_ddl::EditKind::Table),
            &[
                S::Columns,
                S::Keys,
                S::Indexes,
                S::Options,
                S::Partitions,
                S::History
            ]
        );
        assert!(!S::of(nsql_ddl::EditKind::Sequence).contains(&S::Columns));
        assert!(!S::of(nsql_ddl::EditKind::View).contains(&S::Keys));
    }

    fn data() -> TableEditData {
        TableEditData {
            cols: vec![
                ColumnInfo {
                    name: "NAME".into(),
                    data_type: "VARCHAR2(50)".into(),
                    nullable: true,
                    position: 2,
                    default: " 'x' ".into(),
                },
                ColumnInfo {
                    name: "ID".into(),
                    data_type: "NUMBER".into(),
                    nullable: false,
                    position: 1,
                    default: String::new(),
                },
            ],
            detail: TableDetail {
                keys: vec![KeyDef {
                    name: "T_PK".into(),
                    kind: 'P',
                    cols: vec!["ID".into()],
                    ref_table: None,
                    ref_cols: vec![],
                }],
                indexes: vec![
                    IndexDef {
                        name: "T_PK".into(),
                        unique: true,
                        cols: vec!["ID".into()],
                    },
                    IndexDef {
                        name: "T_IX1".into(),
                        unique: false,
                        cols: vec!["NAME".into()],
                    },
                ],
                comment: Some("tbl".into()),
                col_comments: vec![("NAME".into(), "nm".into())],
            },
            counts: vec![],
            key_extra: None,
            index_extra: None,
            index_comment: None,
            col_deps: None,
            col_extra: None,
            options: None,
            partitions: None,
            rebuild_src: None,
        }
    }

    #[test]
    fn mssql_note_names_objects_that_use_a_changed_column() {
        use nsql_ddl::{Column, Dialect as D, Index, Table};
        let col = |n: &str, ty: &str, nullable: bool| Column {
            name: n.into(),
            data_type: ty.into(),
            nullable,
            ..Column::default()
        };
        let orig = Table {
            name: "T".into(),
            columns: vec![col("A", "int", true), col("B", "int", true)],
            indexes: vec![Index {
                name: "T_A_IX".into(),
                cols: vec!["A".into()],
                ..Index::default()
            }],
            ..Table::default()
        };
        let mut edit = orig.editable();
        edit.columns[0].nullable = false;
        edit.columns[1].nullable = false;
        let n = mssql_bound_notes(D::Mssql, &orig, &edit, &[]);
        // 인덱스에 든 A만 알린다(B는 묶인 것이 없다) · 다른 방언은 알리지 않는다.
        assert!(n.contains("column A is used by T_A_IX"), "{n}");
        assert!(!n.contains("column B"));
        assert_eq!(n.lines().count(), 1);
        assert!(mssql_bound_notes(D::Oracle, &orig, &edit, &[]).is_empty());
        assert!(mssql_bound_notes(D::Mssql, &orig, &orig.editable(), &[]).is_empty());
        // 12-03: 포함 컬럼 · 필터 조건이 말하는 컬럼 · 편집 모델 밖의 것(들어오는 외래 키 · 통계 · 계산 열)도 알린다.
        let orig2 = Table {
            name: "T".into(),
            columns: vec![
                col("A", "int", true),
                col("B", "int", true),
                col("QTY", "int", true),
                col("QTY2", "int", true),
            ],
            indexes: vec![Index {
                name: "T_INC".into(),
                cols: vec!["A".into()],
                options: "INCLUDE (B) WHERE ([qty]>(0))".into(),
                ..Index::default()
            }],
            ..Table::default()
        };
        let mut e2 = orig2.editable();
        e2.columns[1].nullable = false; // B = 포함 컬럼
        e2.columns[2].nullable = false; // QTY = 필터 조건
        e2.columns[3].nullable = false; // QTY2 = 조건의 낱말이 아니다 · 모델 밖 통계만
        let deps = vec![
            ("QTY2".to_string(), "statistics ST_Q2".to_string()),
            ("A".to_string(), "foreign key FK_X on dbo.CHILD".to_string()),
        ];
        let n = mssql_bound_notes(D::Mssql, &orig2, &e2, &deps);
        assert!(n.contains("column B is used by T_INC"), "{n}");
        assert!(n.contains("column QTY is used by T_INC"), "{n}");
        assert!(n.contains("column QTY2 is used by statistics ST_Q2"), "{n}");
        assert!(!n.contains("column A "), "{n}"); // A는 바꾸지 않았다
        assert_eq!(n.lines().count(), 3, "{n}");
        assert!(mentions_column("([qty]>(0))", "QTY") && !mentions_column("([qty2]>(0))", "qty"));
        // ★ 12-05: 계산 컬럼이 쓰는 컬럼의 이름을 바꾸면 미리 알린다 · 통계만 걸린 컬럼의 이름 변경은 알리지 않는다(서버가 받는다).
        let mut e3 = orig2.editable();
        e3.columns[0].name = "A2".into(); // A = 계산 컬럼 C가 쓴다
        e3.columns[3].name = "QTY3".into(); // QTY2 = 통계만
        let deps3 = vec![
            ("A".to_string(), "computed column C".to_string()),
            ("QTY2".to_string(), "statistics ST_Q2".to_string()),
        ];
        let n3 = mssql_bound_notes(D::Mssql, &orig2, &e3, &deps3);
        assert!(
            n3.contains("column A is used by computed column C - SQL Server refuses to rename"),
            "{n3}"
        );
        assert_eq!(n3.lines().count(), 1, "{n3}");
    }

    #[test]
    fn crash_report_keeps_message_and_state_and_is_written_atomically() {
        let body = crash_report(
            "2026-11-29 01:02:03",
            "tbl:APP.T",
            "index out of bounds",
            "table=APP.T\n",
        );
        assert!(body.contains("Error: index out of bounds"));
        assert!(body.contains("Tab: tbl:APP.T"));
        assert!(body.ends_with("table=APP.T\n"));
        assert!(crash_report("t", "k", "", "").contains("Error: (no message)"));
        let dir = std::env::temp_dir().join(format!("nsql-crash-test-{}", std::process::id()));
        let f = write_crash_report_in(&dir, "20261129010203000", &body).expect("crash report test");
        assert_eq!(
            f.file_name().expect("crash report test"),
            "objedit-20261129010203000.txt"
        );
        assert_eq!(
            std::fs::read_to_string(&f).expect("crash report test"),
            body
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_orders_columns_and_hides_key_indexes() {
        let m = to_model("APP", "T", &data());
        assert_eq!(
            m.columns
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["ID", "NAME"]
        );
        assert_eq!(m.columns[1].default, "'x'");
        assert_eq!(m.columns[1].comment, "nm");
        assert_eq!(m.comment, "tbl");
        assert_eq!(m.indexes.len(), 1);
        assert_eq!(m.indexes[0].name, "T_IX1");
        // 같은 것을 두 번 읽으면 같다(적용 직전 재확인의 전제).
        assert_eq!(m, to_model("APP", "T", &data()));
    }

    #[test]
    fn header_reports_only_nonzero_checks() {
        let plan = nsql_ddl::Plan {
            stmts: vec![nsql_ddl::Stmt {
                sql: "ALTER TABLE T DROP COLUMN X".into(),
                risk: Risk::Danger,
            }],
            blocked: vec![nsql_ddl::Blocked {
                what: "Y".into(),
                reason: Reason::NeedsRebuild,
            }],
        };
        let checks = vec![
            (CheckKind::ValueRows, "X".to_string()),
            (CheckKind::NullRows, "Z".to_string()),
        ];
        let h = preview_header("T", &plan, &checks, &[Some(7), Some(0)], true, "");
        assert!(h.contains("1 statement(s)"));
        assert!(h.contains("PRODUCTION"));
        assert!(h.contains("DANGER"));
        assert!(h.contains("X: 7 row(s) have a value"));
        assert!(!h.contains("Z:"));
        assert!(h.contains("NOT APPLIED: Y needs table re-creation"));
    }

    #[test]
    fn edited_script_splits_per_dialect_and_drops_comment_only_parts() {
        let ora =
            "-- header\n\nALTER TABLE T ADD (A NUMBER);\n-- note\nCOMMENT ON TABLE T IS 'x;y';\n";
        let s = edited_statements(nsql_ddl::Dialect::Oracle, ora);
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(s[0].ends_with("ALTER TABLE T ADD (A NUMBER)"));
        assert!(s[1].ends_with("COMMENT ON TABLE T IS 'x;y'"));
        let ms = "-- header\nGO\nDECLARE @a int = 1; IF @a = 1 EXEC(N'x')\nGO\nALTER TABLE t ADD c int NULL\ngo\n";
        let s = edited_statements(nsql_ddl::Dialect::Mssql, ms);
        assert_eq!(
            s,
            [
                "DECLARE @a int = 1; IF @a = 1 EXEC(N'x')",
                "ALTER TABLE t ADD c int NULL"
            ]
        );
        assert!(edited_statements(nsql_ddl::Dialect::Postgres, "-- only a comment\n\n").is_empty());
    }

    #[test]
    fn applied_script_header_says_what_ran() {
        let ok = applied_script(
            "APP.T",
            "2026-11-27 23:00:00.000",
            2,
            2,
            true,
            false,
            "A;\nB;\n",
        );
        assert!(!ok.contains("Source:"));
        assert!(ok.starts_with(
            "-- Nexa SQL table editor: APP.T - applied 2 of 2 statement(s) at 2026-11-27"
        ));
        assert!(!ok.contains("STOPPED"));
        assert!(ok.ends_with("\nA;\nB;\n"));
        // 12-01: 고친 스크립트를 끝까지 보냈으면 원문 그대로(주석 보존) · 도중에 멈췄으면 보낸 문장만.
        assert_eq!(
            applied_body(Some("-- why\nA;\n\n"), 2, 2, "A;\n"),
            "-- why\nA;\n"
        );
        assert_eq!(applied_body(Some("-- why\nA;\nB;\n"), 1, 2, "A;\n"), "A;\n");
        assert_eq!(applied_body(None, 2, 2, "A;\n"), "A;\n");
        let bad = applied_script("APP.T", "x", 1, 3, false, true, "A;\nB;\n");
        assert!(bad.contains("-- Source: script edited in the preview window"));
        assert!(bad.contains("applied 1 of 3"));
        assert!(bad.contains("-- STOPPED: the last statement below failed"));
    }

    #[test]
    fn model_takes_fk_rule_and_check_expression_from_extras() {
        let mut d = data();
        d.detail.keys.push(KeyDef {
            name: "T_FK".into(),
            kind: 'R',
            cols: vec!["ID".into()],
            ref_table: Some("P".into()),
            ref_cols: vec!["ID".into()],
        });
        d.key_extra = Some(vec![
            nsql_catalog::KeyExtra {
                name: "T_FK".into(),
                kind: 'R',
                on_delete: "CASCADE".into(),
                on_update: "SET NULL".into(),
                ref_table: "OTHER.P".into(),
                ..nsql_catalog::KeyExtra::default()
            },
            nsql_catalog::KeyExtra {
                name: "T_CK".into(),
                kind: 'C',
                check: "ID > 0".into(),
                locked: true,
                ..nsql_catalog::KeyExtra::default()
            },
        ]);
        let m = to_model("APP", "T", &d);
        let fk = m.keys.iter().find(|k| k.name == "T_FK").expect("fk");
        assert_eq!(fk.on_delete, "CASCADE");
        assert_eq!(fk.on_update, "SET NULL");
        // 다른 스키마의 대상 = 덧붙은 속성의 `스키마.테이블`이 이긴다.
        assert_eq!(fk.ref_table, "OTHER.P");
        // 표현 못 하는 속성이 있는 제약만 잠긴다.
        assert_eq!(locked_keys(&d), ["T_CK"]);
        // 속성 항목이 없는 기존 외래 키·체크도 잠긴다(모르는 채로 다시 만들지 않는다).
        d.detail.keys.push(KeyDef {
            name: "SYS_C001".into(),
            kind: 'C',
            cols: vec!["ID".into()],
            ref_table: None,
            ref_cols: vec![],
        });
        assert_eq!(locked_keys(&d), ["T_CK", "SYS_C001"]);
        // 제약 목록에 없던 체크 제약도 들어온다.
        let ck = m.keys.iter().find(|k| k.name == "T_CK").expect("ck");
        assert_eq!((ck.kind, ck.check.as_str()), (KeyKind::Check, "ID > 0"));
    }

    /// 재생성 보고 글: 커밋 = 행 수 · 실패 = "되돌렸다 · 원본 그대로" + 사유 · 되돌리기 실패 = ROLLBACK 안내 · 외래 키 경고는 덧붙는다.
    #[test]
    fn rebuild_report_texts() {
        use nsql_run::rebuild::{RebuildDenied, RebuildFail, RebuildReport};
        nsql_i18n::set_lang(nsql_i18n::Lang::En);
        let ok = RebuildReport {
            committed: true,
            rows: 3,
            ..Default::default()
        };
        assert_eq!(
            rebuild_report_text(&ok, false),
            "Table re-created · 3 row(s) kept"
        );
        assert_eq!(
            rebuild_report_text(&ok, true),
            "View re-created under the new name"
        );
        let fail = RebuildReport {
            rolled_back: true,
            fail: Some(RebuildFail::RowCount {
                before: 3,
                after: 2,
            }),
            ..Default::default()
        };
        let s = rebuild_report_text(&fail, false);
        assert!(
            s.contains("rolled back") && s.contains("3 before, 2 after"),
            "{s}"
        );
        let stuck = RebuildReport {
            rollback_needed: true,
            fk_restore_failed: true,
            fail: Some(RebuildFail::ViewBroken("v".into())),
            ..Default::default()
        };
        let s = rebuild_report_text(&stuck, false);
        assert!(
            s.contains("run ROLLBACK") && s.contains("view v") && s.contains("PRAGMA foreign_keys"),
            "{s}"
        );
        let denied = RebuildReport {
            denied: Some(RebuildDenied::TxOpen),
            ..Default::default()
        };
        assert!(rebuild_report_text(&denied, false).contains("not started: a transaction is open"));
    }

    #[test]
    fn dialect_map() {
        assert_eq!(tb_dialect(Dialect::Oracle), Some(nsql_ddl::Dialect::Oracle));
        assert_eq!(tb_dialect(Dialect::Odbc), None);
        assert_eq!(tb_dialect(Dialect::Db2), None);
    }
}
