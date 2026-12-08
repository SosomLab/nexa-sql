//! SQLite 테이블 재생성의 계획(docs/132 §8 · 의존 0 · 순수) — 편집 모델에서 실행기(`nsql_run::rebuild`)가 돌릴 문장들을 만든다.
//!
//! 재생성은 원본 테이블을 **모델에서 다시 만든다**. 모델이 담지 못하는 것(체크 제약 · 콜레이션 · 자동 증가 · 생성 컬럼 …)이
//! 원본에 있으면 다시 만든 테이블에서 조용히 사라진다 → [`fidelity`]가 원본 정의 글을 훑어 그런 테이블은 **거절**한다
//! (보수적 생성 원칙 100 §5 · 데이터 보호 61 §1-7). 거절된 테이블은 종전처럼 "재생성 필요"로 막힌 채 남는다.

use crate::render::{create_table, ident, index_create_public};
use crate::{Dialect, Index, KeyKind, Table};

/// 재생성에 필요한 원본 정의(전부 `sqlite_master`의 글 그대로).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RebuildSource {
    /// 원본 테이블의 `CREATE TABLE` 글.
    pub create_sql: String,
    /// 이 테이블의 인덱스(이름, `CREATE INDEX` 글) — 자동 인덱스(글 없음)는 빠져 있다.
    pub indexes: Vec<(String, String)>,
    /// 이 테이블의 트리거 글.
    pub triggers: Vec<String>,
    /// 데이터베이스의 뷰 전부(이름, `CREATE VIEW` 글) — 이 테이블에 기대는 것은 계획기가 고른다.
    pub views: Vec<(String, String)>,
}

/// 실행기에 넘길 문장 묶음(`nsql_run::rebuild::RebuildScript`와 같은 꼴 — 호스트가 옮겨 담는다).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RebuildPlan {
    pub table: String,
    pub temp: String,
    pub drop_views: Vec<String>,
    pub create: String,
    pub copy: String,
    pub drop: String,
    pub rename: String,
    pub recreate: Vec<String>,
    pub view_checks: Vec<String>,
    /// 테이블 이름도 바꿨을 때만: 원래 이름으로 다 되살린 **뒤** 한 번 더 `ALTER TABLE <원본> RENAME TO <새 이름>`(T-525 · 12-08).
    /// 서버가 트리거 · 뷰 · 다른 테이블의 외래 키 글을 새 이름으로 따라 고친다(이름만 바꾸는 길과 같은 문장). 없으면 빈 글.
    pub final_rename: String,
    /// 끝난 뒤의 테이블 이름(인용 · 행 수 확인용) — 이름을 바꾸지 않으면 `table`과 같다.
    pub final_table: String,
}

impl RebuildPlan {
    /// 미리보기에 보일 문장들(실행 순서 · 검증 단계는 주석이 아니라 실행기가 한다).
    #[must_use]
    pub fn statements(&self) -> Vec<String> {
        let mut v = vec![self.create.clone(), self.copy.clone()];
        v.extend(self.drop_views.iter().cloned());
        v.push(self.drop.clone());
        v.push(self.rename.clone());
        v.extend(self.recreate.iter().cloned());
        v.push(self.final_rename.clone());
        // 뷰만 바꾸는 계획(`view_rename`)은 테이블 문장이 비어 있다.
        v.retain(|s| !s.is_empty());
        v
    }
}

/// 재생성하지 않는 까닭(화면이 "재생성 필요" 사유 옆에 보인다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebuildRefusal {
    /// 원본 정의를 읽지 못했다.
    NoSource,
    /// 모델이 담지 못하는 기능이 원본에 있다(그 낱말).
    Feature(&'static str),
    /// 원본 정의와 모델의 개수가 맞지 않는다(무엇이) — 모델이 원본을 온전히 담았다고 볼 수 없다.
    Mismatch(&'static str),
    /// 편집 뒤 컬럼이 하나도 없거나 이름이 비었다.
    NoColumns,
    /// 테이블 이름도 함께 바꿨다 — 재생성은 원래 이름으로 되돌려 놓는다(이름 변경은 따로 적용).
    Renamed,
}

/// 뷰 이름 변경으로 갈지의 판정([`decide`]와 같은 규칙 · 계획기만 [`view_rename`]).
pub fn decide_view(
    enabled: bool,
    needs_rebuild: bool,
    src: Option<&RebuildSource>,
    old: &str,
    new: &str,
) -> Option<Result<RebuildPlan, RebuildRefusal>> {
    if !(enabled && needs_rebuild) {
        return None;
    }
    Some(match src {
        None => Err(RebuildRefusal::NoSource),
        Some(src) => view_rename(old, new, src),
    })
}

/// `CREATE VIEW` 글의 머리에서 뷰 이름(스키마 한정 포함)이 차지하는 글자 구간. 순수.
/// 머리에 주석이 끼어 있거나 · `TEMP` 뷰이거나 · 꼴을 알아보지 못하면 거절(모르는 글을 고쳐 쓰지 않는다).
fn view_name_span(sql: &str) -> Result<(usize, usize), RebuildRefusal> {
    const BAD: RebuildRefusal = RebuildRefusal::Mismatch("view definition");
    let c: Vec<(usize, char)> = sql.char_indices().collect();
    let mut i = 0;
    let ws = |i: &mut usize| {
        while *i < c.len() && c[*i].1.is_whitespace() {
            *i += 1;
        }
    };
    // 낱말 하나(글자 · 숫자 · `_`) — 대문자로.
    let word = |i: &mut usize| -> String {
        let mut w = String::new();
        while *i < c.len() && (c[*i].1.is_alphanumeric() || c[*i].1 == '_') {
            w.push(c[*i].1.to_ascii_uppercase());
            *i += 1;
        }
        w
    };
    // 이름 하나(따옴표 세 가지 · 맨 낱말) — 끝 자리를 돌려준다.
    let name = |i: &mut usize| -> Result<(), RebuildRefusal> {
        let Some(&(_, ch)) = c.get(*i) else {
            return Err(BAD);
        };
        let close = match ch {
            '"' => Some('"'),
            '`' => Some('`'),
            '[' => Some(']'),
            _ => None,
        };
        match close {
            Some(q) => {
                *i += 1;
                loop {
                    let Some(&(_, x)) = c.get(*i) else {
                        return Err(BAD);
                    };
                    *i += 1;
                    if x == q {
                        // 겹쳐 쓴 따옴표(`""`)는 이름의 일부.
                        if q != ']' && c.get(*i).is_some_and(|n| n.1 == q) {
                            *i += 1;
                            continue;
                        }
                        return Ok(());
                    }
                }
            }
            None => {
                let before = *i;
                while *i < c.len()
                    && (c[*i].1.is_alphanumeric() || c[*i].1 == '_' || c[*i].1 == '$')
                {
                    *i += 1;
                }
                if *i == before {
                    Err(BAD)
                } else {
                    Ok(())
                }
            }
        }
    };
    ws(&mut i);
    if word(&mut i) != "CREATE" {
        return Err(BAD);
    }
    ws(&mut i);
    let mut w = word(&mut i);
    if w == "TEMP" || w == "TEMPORARY" {
        return Err(RebuildRefusal::Feature("TEMP"));
    }
    if w != "VIEW" {
        return Err(BAD);
    }
    ws(&mut i);
    // `IF NOT EXISTS`는 이름이 아니다(맨 낱말 `IF` 뒤에 `NOT`이 올 때만).
    let save = i;
    w = word(&mut i);
    if w == "IF" {
        ws(&mut i);
        if word(&mut i) == "NOT" {
            ws(&mut i);
            if word(&mut i) != "EXISTS" {
                return Err(BAD);
            }
            ws(&mut i);
        } else {
            i = save;
        }
    } else {
        i = save;
    }
    let start = i;
    name(&mut i)?;
    if c.get(i).is_some_and(|x| x.1 == '.') {
        i += 1;
        name(&mut i)?;
    }
    // 이름 바로 뒤는 공백 · `(`(컬럼 목록)여야 한다 — 주석 등 다른 것이 붙어 있으면 모르는 꼴.
    match c.get(i) {
        Some(&(_, x)) if x.is_whitespace() || x == '(' => {}
        _ => return Err(BAD),
    }
    let at = |k: usize| c.get(k).map_or(sql.len(), |x| x.0);
    Ok((at(start), at(i)))
}

/// SQLite 뷰 이름 변경의 계획(132 §6 · SQLite에는 `ALTER VIEW … RENAME`이 없다): 옛 뷰를 지우고 **원본 글의 이름만 바꿔**
/// 다시 만든다 — 실행기가 한 트랜잭션으로 돌리고 새 뷰가 열리는지 확인한다. 그 뷰에 기대는 다른 뷰 · 트리거가 있으면
/// 거절(이름을 바꾸면 그것들이 조용히 깨진다).
pub fn view_rename(
    old: &str,
    new: &str,
    src: &RebuildSource,
) -> Result<RebuildPlan, RebuildRefusal> {
    let new = new.trim();
    if new.is_empty() || src.create_sql.trim().is_empty() {
        return Err(RebuildRefusal::NoSource);
    }
    if src.views.iter().any(|(_, sql)| mentions(sql, old)) {
        return Err(RebuildRefusal::Feature("a dependent view"));
    }
    if src.triggers.iter().any(|sql| mentions(sql, old)) {
        return Err(RebuildRefusal::Feature("a dependent trigger"));
    }
    let sql = src.create_sql.trim().trim_end_matches(';');
    let (a, b) = view_name_span(sql)?;
    let create = format!("{}{}{}", &sql[..a], ident_q(new), &sql[b..]);
    Ok(RebuildPlan {
        drop_views: vec![format!("DROP VIEW {}", ident_q(old))],
        recreate: vec![create],
        view_checks: vec![format!("SELECT 1 FROM {} LIMIT 0", ident_q(new))],
        ..RebuildPlan::default()
    })
}

/// 재생성으로 갈지의 판정(순수 · MC/DC 시험). `None` = 재생성을 시도하지 않는다(설정이 꺼졌거나 필요한 변경이 없다 →
/// 종전 계획 그대로) · `Some(Err)` = 필요하고 켜져 있지만 거절(막힘 유지 + 사유) · `Some(Ok)` = 재생성 계획.
pub fn decide(
    enabled: bool,
    needs_rebuild: bool,
    src: Option<&RebuildSource>,
    orig: &Table,
    edit: &Table,
) -> Option<Result<RebuildPlan, RebuildRefusal>> {
    if !(enabled && needs_rebuild) {
        return None;
    }
    Some(match src {
        None => Err(RebuildRefusal::NoSource),
        Some(src) => plan(orig, edit, src),
    })
}

/// 따옴표 · 주석 밖의 낱말만 대문자로 뽑는다(`(` · `)` · `,`는 따로 한 낱말). 순수.
fn words(sql: &str) -> Vec<String> {
    let c: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        if !cur.is_empty() {
            out.push(std::mem::take(cur).to_ascii_uppercase());
        }
    };
    while i < c.len() {
        let ch = c[i];
        // 따옴표로 싼 글 · 이름: 닫는 따옴표까지 건너뛴다(겹따옴표 = 이스케이프).
        let close = match ch {
            '\'' => Some('\''),
            '"' => Some('"'),
            '`' => Some('`'),
            '[' => Some(']'),
            _ => None,
        };
        if let Some(q) = close {
            flush(&mut cur, &mut out);
            i += 1;
            while i < c.len() {
                if c[i] == q {
                    if q != ']' && c.get(i + 1) == Some(&q) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            // 따옴표로 싼 것은 "이름/글 하나"로만 남긴다.
            out.push("\u{1}".to_string());
            i += 1;
            continue;
        }
        if ch == '-' && c.get(i + 1) == Some(&'-') {
            flush(&mut cur, &mut out);
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && c.get(i + 1) == Some(&'*') {
            flush(&mut cur, &mut out);
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            flush(&mut cur, &mut out);
            if matches!(ch, '(' | ')' | ',') {
                out.push(ch.to_string());
            }
        }
        i += 1;
    }
    flush(&mut cur, &mut out);
    out
}

fn count_seq(w: &[String], seq: &[&str]) -> usize {
    if seq.is_empty() || w.len() < seq.len() {
        return 0;
    }
    w.windows(seq.len())
        .filter(|win| win.iter().zip(seq).all(|(a, b)| a == b))
        .count()
}

/// 모델이 원본 테이블을 온전히 담고 있는가 — 원본 정의 글을 훑어 ① 모델에 없는 기능의 낱말이 있으면 거절 ② 모델이 담는
/// 것(NOT NULL · DEFAULT · PRIMARY KEY · UNIQUE · 외래 키와 그 규칙)의 **개수**가 글과 맞지 않으면 거절한다. 순수.
pub fn fidelity(create_sql: &str, orig: &Table) -> Result<(), RebuildRefusal> {
    let w = words(create_sql);
    if w.is_empty() {
        return Err(RebuildRefusal::NoSource);
    }
    if count_seq(&w, &["CREATE", "VIRTUAL"]) > 0 {
        return Err(RebuildRefusal::Feature("VIRTUAL TABLE"));
    }
    for (seq, name) in [
        (&["CHECK"][..], "CHECK"),
        (&["COLLATE"][..], "COLLATE"),
        (&["AUTOINCREMENT"][..], "AUTOINCREMENT"),
        (&["GENERATED"][..], "GENERATED"),
        (&["AS", "("][..], "generated column"),
        (&["CONFLICT"][..], "ON CONFLICT"),
        (&["DEFERRABLE"][..], "DEFERRABLE"),
        (&["MATCH"][..], "MATCH"),
        (&["CONSTRAINT"][..], "named constraint"),
        // 내림차순 기본 키는 rowid 별칭이 되지 않는다 — 모델은 그 차이를 모른다.
        (&["DESC"][..], "DESC"),
    ] {
        if count_seq(&w, seq) > 0 {
            return Err(RebuildRefusal::Feature(name));
        }
    }
    let n = |seq: &[&str]| count_seq(&w, seq);
    let fks: Vec<_> = orig
        .keys
        .iter()
        .filter(|k| k.kind == KeyKind::Foreign)
        .collect();
    let checks: [(usize, usize, &'static str); 7] = [
        (
            n(&["NOT", "NULL"]),
            orig.columns.iter().filter(|c| !c.nullable).count(),
            "NOT NULL",
        ),
        (
            n(&["DEFAULT"]),
            orig.columns
                .iter()
                .filter(|c| !c.default.trim().is_empty())
                .count(),
            "DEFAULT",
        ),
        (
            n(&["PRIMARY", "KEY"]),
            orig.keys
                .iter()
                .filter(|k| k.kind == KeyKind::Primary)
                .count(),
            "PRIMARY KEY",
        ),
        (
            n(&["UNIQUE"]),
            orig.keys
                .iter()
                .filter(|k| k.kind == KeyKind::Unique)
                .count(),
            "UNIQUE",
        ),
        (n(&["REFERENCES"]), fks.len(), "REFERENCES"),
        (
            n(&["ON", "DELETE"]),
            fks.iter()
                .filter(|k| !k.on_delete.trim().is_empty())
                .count(),
            "ON DELETE",
        ),
        (
            n(&["ON", "UPDATE"]),
            fks.iter()
                .filter(|k| !k.on_update.trim().is_empty())
                .count(),
            "ON UPDATE",
        ),
    ];
    for (in_sql, in_model, what) in checks {
        if in_sql != in_model {
            return Err(RebuildRefusal::Mismatch(what));
        }
    }
    Ok(())
}

/// 그 글(뷰 · 트리거의 정의)이 이 테이블 이름을 식별자로 쓰는가(따옴표로 싼 이름 포함 · 글 · 주석 안은 제외). 순수.
pub fn mentions(sql: &str, table: &str) -> bool {
    let c: Vec<char> = sql.chars().collect();
    let target = table.to_lowercase();
    let mut i = 0;
    let mut cur = String::new();
    let hit = |cur: &str| cur.to_lowercase() == target;
    while i < c.len() {
        let ch = c[i];
        match ch {
            '\'' => {
                if hit(&cur) {
                    return true;
                }
                cur.clear();
                i += 1;
                while i < c.len() {
                    if c[i] == '\'' {
                        if c.get(i + 1) == Some(&'\'') {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
            }
            '"' | '`' | '[' => {
                if hit(&cur) {
                    return true;
                }
                cur.clear();
                let q = if ch == '[' { ']' } else { ch };
                let mut name = String::new();
                i += 1;
                while i < c.len() && c[i] != q {
                    name.push(c[i]);
                    i += 1;
                }
                if name.to_lowercase() == target {
                    return true;
                }
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                if hit(&cur) {
                    return true;
                }
                cur.clear();
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                if hit(&cur) {
                    return true;
                }
                cur.clear();
                i += 2;
                while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                    i += 1;
                }
                i += 1;
            }
            _ if ch.is_alphanumeric() || ch == '_' => cur.push(ch),
            _ => {
                if hit(&cur) {
                    return true;
                }
                cur.clear();
            }
        }
        i += 1;
    }
    hit(&cur)
}

/// 재생성 계획. 새 테이블은 **편집 모델**에서 만들고(임시 이름) · 살아남은 컬럼만 옛 이름 → 새 이름으로 옮긴다.
/// 인덱스는 그대로 둔 것 = 원본 글 그대로 · 고치거나 새로 만든 것 = 모델에서 · 지운 것 = 없음. 트리거 · 기대는 뷰 = 원본 글 그대로
/// (컬럼 이름을 바꿨는데 그 글이 옛 이름을 쓰면 다시 만들기가 실패한다 = 실행기가 통째로 되돌린다).
pub fn plan(
    orig: &Table,
    edit: &Table,
    src: &RebuildSource,
) -> Result<RebuildPlan, RebuildRefusal> {
    let d = Dialect::Sqlite;
    fidelity(&src.create_sql, orig)?;
    // 이름도 바꿨으면(T-525 · 12-08): 원래 이름으로 재생성을 끝낸 뒤 같은 트랜잭션에서 이름을 한 번 바꾼다 — 인덱스 · 트리거 ·
    // 뷰의 원본 글은 옛 이름 그대로 되살리고, 새 이름으로 고쳐 쓰는 일은 서버의 `RENAME TO`에 맡긴다(글을 직접 고치지 않는다).
    let new_name = edit.name.trim();
    let renamed_to = (new_name != orig.name).then_some(new_name);
    if renamed_to.is_some_and(str::is_empty) {
        return Err(RebuildRefusal::Renamed);
    }
    if edit.columns.is_empty()
        || edit
            .columns
            .iter()
            .any(|c| c.name.trim().is_empty() || c.data_type.trim().is_empty())
    {
        return Err(RebuildRefusal::NoColumns);
    }
    let temp_name = format!("{}__nsql_new", orig.name);
    // 새 테이블 = 편집 모델 그대로(이름만 임시 · 인덱스 · 코멘트는 여기서 만들지 않는다).
    let mut shell = edit.clone();
    shell.name.clone_from(&temp_name);
    shell.schema.clear();
    shell.indexes.clear();
    shell.comment.clear();
    shell.partitions.clear();
    // ★ 원본에서 온 제약은 이름 없이 만든다: 충실도 관문을 지난 원본에는 이름 붙인 제약이 없다 = 모델의 이름(`PRIMARY KEY` ·
    //   `FK_0` …)은 카탈로그가 지어 붙인 것이다. 그대로 쓰면 그 이름이 새 테이블에 박혀 원본에 없던 것이 생기고, 다음
    //   재생성은 "이름 붙인 제약"으로 거절된다(12-06 실측). 사용자가 새로 더하며 적은 이름은 그대로 둔다.
    for k in &mut shell.keys {
        if k.origin.is_some() {
            k.name.clear();
        }
    }
    let create = create_table(d, &shell)
        .into_iter()
        .next()
        .map(|s| s.sql)
        .ok_or(RebuildRefusal::NoColumns)?;
    // 살아남은 컬럼(원본에 있던 것)만 옮긴다 — 새 컬럼은 기본값 · NULL로 채워진다.
    let kept: Vec<(&str, &str)> = edit
        .columns
        .iter()
        .filter_map(|c| {
            let from = c.origin.as_deref()?;
            orig.columns
                .iter()
                .any(|o| o.name == from)
                .then_some((from, c.name.as_str()))
        })
        .collect();
    if kept.is_empty() {
        return Err(RebuildRefusal::NoColumns);
    }
    let table = ident_q(&orig.name);
    let temp = ident_q(&temp_name);
    let copy = format!(
        "INSERT INTO {temp} ({}) SELECT {} FROM {table}",
        kept.iter()
            .map(|(_, to)| ident(d, to))
            .collect::<Vec<_>>()
            .join(", "),
        kept.iter()
            .map(|(from, _)| ident(d, from))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut recreate = Vec::new();
    // 이름을 바꾼 뒤의 테이블 모델(인덱스를 모델에서 만들 때 쓴다).
    let mut renamed = edit.clone();
    renamed.name.clone_from(&orig.name);
    renamed.schema.clear();
    for i in &edit.indexes {
        let same = i
            .origin
            .as_deref()
            .and_then(|o| orig.indexes.iter().find(|x| x.name == o))
            .is_some_and(|o| same_index(o, i));
        let verbatim = i
            .origin
            .as_deref()
            .and_then(|o| src.indexes.iter().find(|(n, _)| n == o))
            .filter(|_| same);
        match verbatim {
            Some((_, sql)) => recreate.push(sql.trim().trim_end_matches(';').to_string()),
            None => recreate.push(index_create_public(d, &renamed, i)),
        }
    }
    recreate.extend(
        src.triggers
            .iter()
            .map(|t| t.trim().trim_end_matches(';').to_string()),
    );
    let deps: Vec<&(String, String)> = src
        .views
        .iter()
        .filter(|(_, sql)| mentions(sql, &orig.name))
        .collect();
    let drop_views = deps
        .iter()
        .map(|(n, _)| format!("DROP VIEW {}", ident_q(n)))
        .collect();
    recreate.extend(
        deps.iter()
            .map(|(_, sql)| sql.trim().trim_end_matches(';').to_string()),
    );
    let view_checks = deps
        .iter()
        .map(|(n, _)| format!("SELECT 1 FROM {} LIMIT 0", ident_q(n)))
        .collect();
    let final_table = renamed_to.map_or_else(|| table.clone(), ident_q);
    let final_rename = renamed_to.map_or_else(String::new, |_| {
        format!("ALTER TABLE {table} RENAME TO {final_table}")
    });
    Ok(RebuildPlan {
        drop: format!("DROP TABLE {table}"),
        rename: format!("ALTER TABLE {temp} RENAME TO {table}"),
        final_rename,
        final_table,
        table,
        temp,
        drop_views,
        create,
        copy,
        recreate,
        view_checks,
    })
}

/// 늘 따옴표로 싼 이름(임시 이름 · 원본 이름이 예약어여도 안전하게).
fn ident_q(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn same_index(a: &Index, b: &Index) -> bool {
    a.name == b.name && a.unique == b.unique && a.cols == b.cols && a.options == b.options
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Column, Key};

    fn col(name: &str, ty: &str, nullable: bool, default: &str) -> Column {
        Column {
            name: name.into(),
            data_type: ty.into(),
            nullable,
            default: default.into(),
            ..Column::default()
        }
    }

    const SQL: &str = "CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT NOT NULL, qty TEXT DEFAULT '0', pid INTEGER REFERENCES parent (id) ON DELETE CASCADE)";

    fn orig() -> Table {
        Table {
            name: "item".into(),
            columns: vec![
                col("id", "INTEGER", true, ""),
                col("name", "TEXT", false, ""),
                col("qty", "TEXT", true, "'0'"),
                col("pid", "INTEGER", true, ""),
            ],
            keys: vec![
                Key {
                    name: "item_pk".into(),
                    kind: KeyKind::Primary,
                    cols: vec!["id".into()],
                    ..Key::default()
                },
                Key {
                    name: "item_fk".into(),
                    kind: KeyKind::Foreign,
                    cols: vec!["pid".into()],
                    ref_table: "parent".into(),
                    ref_cols: vec!["id".into()],
                    on_delete: "CASCADE".into(),
                    ..Key::default()
                },
            ],
            indexes: vec![Index {
                name: "item_name".into(),
                cols: vec!["name".into()],
                ..Index::default()
            }],
            ..Table::default()
        }
    }

    fn src() -> RebuildSource {
        RebuildSource {
            create_sql: SQL.into(),
            indexes: vec![(
                "item_name".into(),
                "CREATE INDEX item_name ON item (name)".into(),
            )],
            triggers: vec![
                "CREATE TRIGGER item_ai AFTER INSERT ON item BEGIN SELECT 1; END".into(),
            ],
            views: vec![
                (
                    "item_v".into(),
                    "CREATE VIEW item_v AS SELECT id FROM item".into(),
                ),
                // 이름이 글 · 주석 안에만 있는 뷰 · 다른 테이블의 뷰는 건드리지 않는다.
                (
                    "other_v".into(),
                    "CREATE VIEW other_v AS SELECT 'item' AS t FROM items /* item */".into(),
                ),
            ],
        }
    }

    /// 충실도: 모델이 온전히 담은 테이블은 통과 · 모델에 없는 기능 · 개수 불일치는 거절.
    #[test]
    fn fidelity_refuses_what_the_model_cannot_carry() {
        assert_eq!(fidelity(SQL, &orig()), Ok(()));
        for (sql, why) in [
            (
                "CREATE TABLE t (id INTEGER PRIMARY KEY, n TEXT CHECK (n <> ''))",
                RebuildRefusal::Feature("CHECK"),
            ),
            (
                "CREATE TABLE t (id INTEGER PRIMARY KEY AUTOINCREMENT)",
                RebuildRefusal::Feature("AUTOINCREMENT"),
            ),
            (
                "CREATE TABLE t (n TEXT COLLATE NOCASE)",
                RebuildRefusal::Feature("COLLATE"),
            ),
            (
                "CREATE TABLE t (a INT, b INT AS (a * 2))",
                RebuildRefusal::Feature("generated column"),
            ),
            (
                "CREATE VIRTUAL TABLE t USING fts5(body)",
                RebuildRefusal::Feature("VIRTUAL TABLE"),
            ),
            ("", RebuildRefusal::NoSource),
        ] {
            assert_eq!(fidelity(sql, &orig()), Err(why), "{sql}");
        }
        // 글 · 주석 · 따옴표 이름 안의 낱말에는 속지 않는다.
        let quiet = "CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT NOT NULL, qty TEXT DEFAULT 'CHECK COLLATE', \"check\" INTEGER REFERENCES parent (id) ON DELETE CASCADE) -- AUTOINCREMENT";
        assert_eq!(fidelity(quiet, &orig()), Ok(()));
        // 개수 불일치: 모델이 외래 키의 삭제 규칙을 모른다 → 다시 만들면 규칙이 사라진다 = 거절.
        let mut m = orig();
        m.keys[1].on_delete.clear();
        assert_eq!(
            fidelity(SQL, &m),
            Err(RebuildRefusal::Mismatch("ON DELETE"))
        );
        let mut m = orig();
        m.columns[1].nullable = true;
        assert_eq!(fidelity(SQL, &m), Err(RebuildRefusal::Mismatch("NOT NULL")));
        let mut m = orig();
        m.keys.remove(1);
        assert_eq!(
            fidelity(SQL, &m),
            Err(RebuildRefusal::Mismatch("REFERENCES"))
        );
    }

    /// 계획: 타입을 바꾸고 · 컬럼 이름을 바꾸고 · 컬럼 하나를 더하고 하나를 지운다.
    #[test]
    fn plan_copies_surviving_columns_by_old_name() {
        let o = orig();
        let mut e = o.editable();
        e.columns[2].data_type = "INTEGER".into();
        e.columns[1].name = "title".into();
        e.columns.push(col("note", "TEXT", true, ""));
        let p = plan(&o, &e, &src()).expect("plan");
        assert_eq!(p.table, "\"item\"");
        assert_eq!(p.temp, "\"item__nsql_new\"");
        assert!(
            p.create.starts_with("CREATE TABLE item__nsql_new ("),
            "{}",
            p.create
        );
        assert!(p.create.contains("qty INTEGER DEFAULT '0'"), "{}", p.create);
        assert!(p.create.contains("title TEXT NOT NULL"), "{}", p.create);
        assert!(p.create.contains("ON DELETE CASCADE"), "{}", p.create);
        // 카탈로그가 지어 붙인 제약 이름은 새 테이블에 박히지 않는다 → 다시 만든 글도 충실도 관문을 지난다.
        assert!(!p.create.contains("CONSTRAINT"), "{}", p.create);
        assert_eq!(
            fidelity(&p.create.replace("item__nsql_new", "item"), &e),
            Ok(())
        );
        assert_eq!(
            p.copy,
            "INSERT INTO \"item__nsql_new\" (id, title, qty, pid) SELECT id, name, qty, pid FROM \"item\""
        );
        assert_eq!(p.drop, "DROP TABLE \"item\"");
        assert_eq!(
            p.rename,
            "ALTER TABLE \"item__nsql_new\" RENAME TO \"item\""
        );
        // 기대는 뷰만 지우고 다시 만든다 · 열어 본다.
        assert_eq!(p.drop_views, vec!["DROP VIEW \"item_v\""]);
        assert_eq!(p.view_checks, vec!["SELECT 1 FROM \"item_v\" LIMIT 0"]);
        // 그대로 둔 인덱스 = 원본 글 · 그 뒤 트리거 · 뷰.
        assert_eq!(
            p.recreate,
            vec![
                "CREATE INDEX item_name ON item (name)",
                "CREATE TRIGGER item_ai AFTER INSERT ON item BEGIN SELECT 1; END",
                "CREATE VIEW item_v AS SELECT id FROM item",
            ]
        );
        // 컬럼을 지우면 옮기는 목록에서 빠진다.
        let mut d = o.editable();
        d.columns.remove(2);
        let p = plan(&o, &d, &src()).expect("plan");
        assert!(
            p.copy.contains("(id, name, pid) SELECT id, name, pid"),
            "{}",
            p.copy
        );
    }

    /// 인덱스: 고친 것 · 새 것은 모델에서 · 지운 것은 없다.
    #[test]
    fn plan_rebuilds_changed_indexes_from_the_model() {
        let o = orig();
        let mut e = o.editable();
        e.indexes[0].unique = true;
        e.indexes.push(Index {
            name: "item_qty".into(),
            cols: vec!["qty".into()],
            ..Index::default()
        });
        let p = plan(&o, &e, &src()).expect("plan");
        assert_eq!(
            p.recreate[0],
            "CREATE UNIQUE INDEX item_name ON item (name)"
        );
        assert_eq!(p.recreate[1], "CREATE INDEX item_qty ON item (qty)");
        let mut none = o.editable();
        none.indexes.clear();
        let p = plan(&o, &none, &src()).expect("plan");
        assert!(!p.recreate.iter().any(|s| s.contains("INDEX")));
    }

    #[test]
    fn plan_refusals() {
        let o = orig();
        let mut e = o.editable();
        e.columns.clear();
        assert_eq!(plan(&o, &e, &src()), Err(RebuildRefusal::NoColumns));
        let mut bad = src();
        bad.create_sql = "CREATE TABLE item (id INTEGER PRIMARY KEY AUTOINCREMENT)".into();
        assert_eq!(
            plan(&o, &o.editable(), &bad),
            Err(RebuildRefusal::Feature("AUTOINCREMENT"))
        );
    }

    /// 판정의 MC/DC: 설정 · 필요 · 원천이 저마다 결과를 뒤집는다 + 이름 변경은 거절.
    #[test]
    fn decide_mcdc() {
        let (o, s) = (orig(), src());
        let mut e = o.editable();
        e.columns[2].data_type = "INTEGER".into();
        // 기준: 켬 · 필요 · 원천 있음 = 계획.
        assert!(matches!(decide(true, true, Some(&s), &o, &e), Some(Ok(_))));
        // 설정만 끔 → 시도하지 않는다.
        assert!(decide(false, true, Some(&s), &o, &e).is_none());
        // 필요만 없음 → 시도하지 않는다.
        assert!(decide(true, false, Some(&s), &o, &e).is_none());
        // 원천만 없음 → 거절.
        assert_eq!(
            decide(true, true, None, &o, &e),
            Some(Err(RebuildRefusal::NoSource))
        );
        // 이름도 바꿨다 → 원래 이름으로 재생성한 뒤 맨 끝에서 이름을 한 번 바꾼다(12-08 · 종전 = 거절).
        e.name = "other".into();
        let rp = decide(true, true, Some(&s), &o, &e)
            .expect("tried")
            .expect("planned");
        assert_eq!(rp.final_table, "\"other\"");
        assert_eq!(
            rp.final_rename,
            format!("ALTER TABLE {} RENAME TO \"other\"", rp.table)
        );
        assert_eq!(rp.statements().last(), Some(&rp.final_rename));
        // 임시 → 원래 이름은 그대로(인덱스 · 트리거 · 뷰를 옛 이름으로 되살린 뒤에 새 이름).
        assert_eq!(
            rp.rename,
            format!("ALTER TABLE {} RENAME TO {}", rp.temp, rp.table)
        );
        // 이름을 비우면 거절.
        e.name = "  ".into();
        assert_eq!(
            decide(true, true, Some(&s), &o, &e),
            Some(Err(RebuildRefusal::Renamed))
        );
    }

    /// 뷰 이름 변경: 원본 글의 이름 자리만 바뀐다(따옴표 · 스키마 한정 · IF NOT EXISTS · 컬럼 목록) · 본문은 그대로 ·
    /// 기대는 뷰 · 트리거 · TEMP · 모르는 꼴은 거절.
    #[test]
    fn view_rename_rewrites_only_the_name() {
        let src = |sql: &str| RebuildSource {
            create_sql: sql.into(),
            ..RebuildSource::default()
        };
        let made = |sql: &str| view_rename("v", "w", &src(sql)).map(|p| p.recreate[0].clone());
        assert_eq!(
            made("CREATE VIEW v AS SELECT v.id FROM t AS v;").as_deref(),
            Ok("CREATE VIEW \"w\" AS SELECT v.id FROM t AS v")
        );
        assert_eq!(
            made("create view if not exists main.\"v\"(a, b) as select 1, 2").as_deref(),
            Ok("create view if not exists \"w\"(a, b) as select 1, 2")
        );
        assert_eq!(
            made("CREATE VIEW [v] AS SELECT 1").as_deref(),
            Ok("CREATE VIEW \"w\" AS SELECT 1")
        );
        // 이름이 `if`인 뷰(IF NOT EXISTS가 아니다).
        assert_eq!(
            view_rename("if", "w", &src("CREATE VIEW if AS SELECT 1"))
                .map(|p| p.recreate[0].clone())
                .as_deref(),
            Ok("CREATE VIEW \"w\" AS SELECT 1")
        );
        let p = view_rename("v", "w", &src("CREATE VIEW v AS SELECT 1")).expect("plan");
        assert_eq!(
            p.statements(),
            vec!["DROP VIEW \"v\"", "CREATE VIEW \"w\" AS SELECT 1"]
        );
        assert_eq!(p.view_checks, vec!["SELECT 1 FROM \"w\" LIMIT 0"]);
        assert!(p.table.is_empty());
        // 거절.
        assert_eq!(
            made("CREATE TEMP VIEW v AS SELECT 1"),
            Err(RebuildRefusal::Feature("TEMP"))
        );
        assert_eq!(
            made("CREATE VIEW /* x */ v AS SELECT 1"),
            Err(RebuildRefusal::Mismatch("view definition"))
        );
        assert_eq!(
            made("CREATE VIEW v-- x\n AS SELECT 1"),
            Err(RebuildRefusal::Mismatch("view definition"))
        );
        let mut s = src("CREATE VIEW v AS SELECT 1");
        s.views
            .push(("u".into(), "CREATE VIEW u AS SELECT * FROM v".into()));
        assert_eq!(
            view_rename("v", "w", &s),
            Err(RebuildRefusal::Feature("a dependent view"))
        );
        let mut s = src("CREATE VIEW v AS SELECT 1");
        s.triggers
            .push("CREATE TRIGGER tr INSTEAD OF INSERT ON v BEGIN SELECT 1; END".into());
        assert_eq!(
            view_rename("v", "w", &s),
            Err(RebuildRefusal::Feature("a dependent trigger"))
        );
        // 판정: 설정 · 필요 · 원천.
        let s = src("CREATE VIEW v AS SELECT 1");
        assert!(matches!(
            decide_view(true, true, Some(&s), "v", "w"),
            Some(Ok(_))
        ));
        assert!(decide_view(false, true, Some(&s), "v", "w").is_none());
        assert!(decide_view(true, false, Some(&s), "v", "w").is_none());
        assert_eq!(
            decide_view(true, true, None, "v", "w"),
            Some(Err(RebuildRefusal::NoSource))
        );
    }

    #[test]
    fn mentions_sees_identifiers_only() {
        assert!(mentions("SELECT * FROM item", "item"));
        assert!(mentions("SELECT * FROM \"Item\" i", "item"));
        assert!(mentions("SELECT * FROM main.item", "item"));
        assert!(!mentions("SELECT * FROM items", "item"));
        assert!(!mentions("SELECT 'item' FROM t -- item", "item"));
        assert!(!mentions("SELECT 1 /* item */ FROM t", "item"));
    }
}
