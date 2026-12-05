//! `nsql project vars` — 프로젝트 파일의 경로 변수(T-172 ③ · docs/73 §4-2 · D-583 ①).
//!
//! 규칙은 `nsql_settings::projvars` 한 곳(GUI와 공용): 이름 꼴 · 앵커 · PC별 대응표 · 헤더의 `vars`/`id`/`version`.
//! 프로젝트 파일은 헤더(JSON)의 그 키들만 바꾸고 나머지 키 · 탭 payload 블록은 그대로 되붙인다(`nsql bookmark --project`와 같은 방식 ·
//! GUI가 다음 저장 때 자기 서식으로 다시 쓴다).
//!
//! - `vars <file>` — 목록(탭 구분: 이름 · 상태 · 쓰임 수 · 이 PC의 폴더 · 파일의 정의). 상태 = `ok` · `missing` · `undefined`.
//! - `vars <file> set 이름=폴더` — **이 PC의 폴더**(설정 `project.pc_paths` · 있는 폴더여야 한다) · `--shared` = 파일의 정의.
//! - `vars <file> unset 이름` — 이 PC의 폴더를 지운다 · `--shared` = 파일의 정의를 지운다(그 앵커로 적힌 경로는 남는다).
//!
//! GUI와 다른 점: GUI는 열린 탭이 쓰는 정의의 자리 바꾸기 · 지우기를 막지만(그 탭이 변수 밖에 남는다), CLI는 파일의 글만 다루므로
//! 막지 않는다(경로는 `${var:이름}/…` 그대로라 정의를 따라간다).

use crate::Opts;
use nsql_i18n::area::CliProjectMsg as M;
use nsql_i18n::{t, tf};
use nsql_settings::json::{dump, parse, Json};
use nsql_settings::projfile::{self, Blob};
use nsql_settings::projvars::{self as pv, VarErr};
use nsql_settings::Settings;
use std::path::{Path, PathBuf};

const PC_PATHS: &str = "project.pc_paths";

fn usage() -> i32 {
    eprintln!(
        "nsql project vars <file.nsql-project>\n\
         nsql project vars <file.nsql-project> set NAME=FOLDER [--shared]\n\
         nsql project vars <file.nsql-project> unset NAME [--shared]"
    );
    2
}

fn fail(msg: String) -> i32 {
    eprintln!("{msg}");
    1
}

/// 프로젝트 파일 헤더(JSON 객체)의 칸들.
type Header = Vec<(String, Json)>;

/// 프로젝트 파일 → (헤더의 칸들, payload 블록).
fn load(path: &Path) -> Result<(Header, Vec<Blob>), String> {
    let shown = path.display().to_string();
    let bytes =
        std::fs::read(path).map_err(|e| tf(M::ErrRead.into(), &[&shown, &e.to_string()]))?;
    let (text, blobs) =
        projfile::split(&bytes).map_err(|e| tf(M::ErrFormat.into(), &[&shown, &e]))?;
    match parse(&text) {
        Ok(Json::Obj(fields)) => Ok((fields, blobs)),
        Ok(_) => Err(tf(M::ErrFormat.into(), &[&shown, "not a JSON object"])),
        Err(e) => Err(tf(M::ErrFormat.into(), &[&shown, &e])),
    }
}

/// 헤더만 바꿔 쓴다(임시 파일 → 이름 바꾸기).
fn save(path: &Path, fields: Header, blobs: &[Blob]) -> Result<(), String> {
    let shown = path.display().to_string();
    let err = |e: std::io::Error| tf(M::ErrWrite.into(), &[&shown, &e.to_string()]);
    let tmp = path.with_extension("nsql-project.tmp");
    std::fs::write(&tmp, projfile::join(&dump(&Json::Obj(fields)), blobs)).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

fn var_err(e: VarErr, name: &str) -> String {
    match e {
        VarErr::Name => tf(M::ErrName.into(), &[name]),
        VarErr::Value => t(M::ErrValue.into()).to_string(),
        VarErr::NoDef => tf(M::ErrNoDef.into(), &[name]),
        VarErr::Newer(v) => tf(M::ErrNewer.into(), &[&v.to_string()]),
    }
}

/// 한 줄의 계산 결과(목록 · 시험 공용).
#[derive(Debug, PartialEq, Eq)]
struct Row {
    name: String,
    status: &'static str,
    uses: usize,
    folder: String,
    shared: String,
}

/// 목록의 줄 — 이 PC의 값이 정의를 덮는다(GUI `var_dirs`와 같은 순서) · `is_dir`은 부르는 쪽이 준다(시험에서 디스크 없이).
fn rows(
    fields: &[(String, Json)],
    pc: &[(String, PathBuf)],
    base: Option<&Path>,
    home: Option<&Path>,
    is_dir: &dyn Fn(&Path) -> bool,
) -> Vec<Row> {
    let mut vars = pv::header_vars(fields);
    // 파일에는 흔적이 없고 이 PC 값만 있는 이름도 보인다.
    for (n, _) in pc {
        if !vars.iter().any(|v| v.name == *n) {
            vars.push(pv::HeaderVar {
                name: n.clone(),
                shared: None,
                uses: 0,
            });
        }
    }
    vars.into_iter()
        .map(|v| {
            let place = pc
                .iter()
                .find(|(n, _)| *n == v.name)
                .map(|(_, d)| d.clone())
                .or_else(|| v.shared.as_deref().map(|s| pv::resolve_def(s, base, home)));
            let status = match &place {
                None => "undefined",
                Some(d) if is_dir(d) => "ok",
                Some(_) => "missing",
            };
            Row {
                name: v.name,
                status,
                uses: v.uses,
                folder: place.map(|d| d.display().to_string()).unwrap_or_default(),
                shared: v.shared.unwrap_or_default(),
            }
        })
        .collect()
}

fn base_of(path: &Path) -> Option<PathBuf> {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    abs.parent().map(Path::to_path_buf)
}

pub(crate) fn cmd_project(o: &Opts) -> i32 {
    let (mut pos, mut shared) = (Vec::new(), false);
    for a in &o.positional {
        match a.as_str() {
            "--shared" => shared = true,
            _ => pos.push(a.as_str()),
        }
    }
    if pos.first() != Some(&"vars") {
        return usage();
    }
    let Some(file) = pos.get(1) else {
        return usage();
    };
    let path = PathBuf::from(file);
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("nsql-project"))
    {
        return fail(tf(M::ErrNotProject.into(), &[file]));
    }
    let (mut fields, blobs) = match load(&path) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let mut settings = match Settings::open_default() {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    let raw = settings.get(PC_PATHS).unwrap_or("").to_string();
    match (pos.get(2).copied(), pos.get(3).copied()) {
        (None, _) => {
            let pc = pv::header_id(&fields)
                .map(|id| pv::pc_paths_vars(&raw, &id))
                .unwrap_or_default();
            let list = rows(
                &fields,
                &pc,
                base_of(&path).as_deref(),
                pv::home_dir().as_deref(),
                &|d| d.is_dir(),
            );
            if list.is_empty() {
                println!("{}", t(M::NoVars.into()));
            }
            for r in list {
                println!(
                    "{}\t{}\t{}\t{}\t{}",
                    r.name, r.status, r.uses, r.folder, r.shared
                );
            }
            0
        }
        (Some("set"), Some(kv)) => {
            let Some((name, value)) = kv.split_once('=') else {
                return fail(t(M::ErrSyntax.into()).to_string());
            };
            let (name, value) = (name.trim(), value.trim());
            if shared {
                if let Err(e) = pv::header_set_var(&mut fields, name, value) {
                    return fail(var_err(e, name));
                }
                if let Err(e) = save(&path, fields, &blobs) {
                    return fail(e);
                }
                println!("{}", tf(M::OkSetShared.into(), &[name, value]));
                return 0;
            }
            if !pv::var_name_ok(name) {
                return fail(tf(M::ErrName.into(), &[name]));
            }
            if value.contains('|') {
                return fail(t(M::ErrBadChar.into()).to_string());
            }
            let dir = std::path::absolute(value).unwrap_or_else(|_| PathBuf::from(value));
            if value.is_empty() || !dir.is_dir() {
                return fail(tf(M::ErrNotDir.into(), &[value]));
            }
            // 대응표의 열쇠 = 파일의 고유 번호 — 없으면 새로 적는다(GUI `ensure_id`와 같은 꼴 = 난수 8바이트 16진).
            let id = match pv::header_id(&fields) {
                Some(id) => id,
                None => {
                    let id: String = match nsql_vault::random_bytes(8) {
                        Ok(b) => b.iter().map(|x| format!("{x:02x}")).collect(),
                        Err(e) => return fail(tf(M::ErrId.into(), &[&e.to_string()])),
                    };
                    pv::header_set_id(&mut fields, &id);
                    if let Err(e) = save(&path, fields, &blobs) {
                        return fail(e);
                    }
                    eprintln!("{}", t(M::NoteId.into()));
                    id
                }
            };
            let key = format!("{}{name}", pv::PC_VAR_KEY);
            let next = pv::pc_paths_set(&raw, &id, &key, &dir);
            if let Err(e) = settings.set(PC_PATHS, &next).map(|_| ()) {
                return fail(e.to_string());
            }
            if let Err(e) = settings.save() {
                return fail(e.to_string());
            }
            println!(
                "{}",
                tf(M::OkSetPc.into(), &[name, &dir.display().to_string()])
            );
            0
        }
        (Some("unset"), Some(name)) => {
            let name = name.trim();
            if shared {
                if let Err(e) = pv::header_unset_var(&mut fields, name) {
                    return fail(var_err(e, name));
                }
                let left = pv::header_vars(&fields)
                    .into_iter()
                    .find(|v| v.name == name)
                    .map_or(0, |v| v.uses);
                if let Err(e) = save(&path, fields, &blobs) {
                    return fail(e);
                }
                println!("{}", tf(M::OkUnsetShared.into(), &[name]));
                if left > 0 {
                    eprintln!(
                        "{}",
                        tf(M::NoteStillUsed.into(), &[&left.to_string(), name])
                    );
                }
                return 0;
            }
            let key = format!("{}{name}", pv::PC_VAR_KEY);
            let Some(id) =
                pv::header_id(&fields).filter(|id| pv::pc_paths_get(&raw, id, &key).is_some())
            else {
                return fail(tf(M::ErrNoPc.into(), &[name]));
            };
            let next = pv::pc_paths_remove(&raw, &id, &key);
            if let Err(e) = settings.set(PC_PATHS, &next).map(|_| ()) {
                return fail(e.to_string());
            }
            if let Err(e) = settings.save() {
                return fail(e.to_string());
            }
            println!("{}", tf(M::OkUnsetPc.into(), &[name]));
            0
        }
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// 목록 줄: 이 PC의 값이 정의를 덮는다 · 상태 셋 · 파일에 없는 이 PC 값도 보인다.
    #[test]
    fn rows_status_and_pc_override() {
        let Json::Obj(f) = parse(
            r#"{"version": 3, "vars": {"A": "/def/a", "B": "rel/b", "H": "${userHome}/h"}, "tabs": [{"path": "${var:A}/x.sql"}, {"path": "${var:N}/y.sql"}]}"#,
        )
        .unwrap() else {
            panic!("object")
        };
        let pc = vec![
            ("A".to_string(), PathBuf::from("/pc/a")),
            ("ONLYPC".to_string(), PathBuf::from("/pc/o")),
        ];
        let here = ["/pc/a", "/home/u/h"];
        let got = rows(
            &f,
            &pc,
            Some(Path::new("/proj")),
            Some(Path::new("/home/u")),
            &|d| here.iter().any(|h| Path::new(h) == d),
        );
        // 폴더는 글자가 아니라 경로로 견준다(Windows는 이어 붙인 자리가 `\\`).
        let brief: Vec<(&str, &str, usize, &Path)> = got
            .iter()
            .map(|r| (r.name.as_str(), r.status, r.uses, Path::new(&r.folder)))
            .collect();
        assert_eq!(
            brief,
            vec![
                ("A", "ok", 1, Path::new("/pc/a")),
                ("B", "missing", 0, Path::new("/proj/rel/b")),
                ("H", "ok", 0, Path::new("/home/u/h")),
                ("N", "undefined", 1, Path::new("")),
                ("ONLYPC", "missing", 0, Path::new("/pc/o")),
            ]
        );
        assert_eq!(got[0].shared, "/def/a");
    }
}
