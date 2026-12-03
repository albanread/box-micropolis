// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// files -- RISC OS files as an engine is given them.  HostFS keeps a
// file's RISC OS type as ",xxx" on the end of its Linux name (a JPEG is
// "Photo,c85"), and a '/' in a RISC OS name is a '.' on the Linux side
// (RISC OS "Letter/docx" is "Letter.docx"); a document's title is its
// RISC OS name.

use std::path::{Path, PathBuf};

/// A file's leaf name, without its type, and its type if HostFS gave one
#[derive(Clone, Debug, PartialEq)]
pub struct Leaf {
    /// the Linux leaf name without ",xxx"
    pub name: String,
    /// the type's three hex digits, lower case
    pub ty: Option<String>,
}

impl Leaf {
    /// The name as the desktop shows it: '.' as RISC OS's '/'
    pub fn title(&self) -> String {
        self.name.replace('.', "/")
    }
}

/// The leaf of a Linux path, its type taken off
pub fn leaf(path: &str) -> Leaf {
    let mut name = Path::new(path).file_name().map(|l| l.to_string_lossy().to_string()).unwrap_or_default();
    let ty = split_type(&name).map(|t| t.to_ascii_lowercase());
    if ty.is_some() {
        name.truncate(name.len() - 4);
    }
    Leaf { name, ty }
}

/// The ",xxx" type on the end of a name or path, if it has one
pub fn ty(path: &str) -> Option<String> {
    split_type(path).map(|t| t.to_ascii_lowercase())
}

fn split_type(name: &str) -> Option<&str> {
    let b = name.as_bytes();
    (b.len() > 4 && b[b.len() - 4] == b',' && b[b.len() - 3..].iter().all(|c| c.is_ascii_hexdigit())).then(|| &name[name.len() - 3..])
}

/// The extension a RISC OS file type is known by elsewhere, as ROSAPPS'
/// engines' libraries know their formats (the box's typemap.txt names more
/// than one for some: this is the one the libraries expect)
pub fn extension(ty: &str) -> Option<&'static str> {
    Some(match ty {
        "b60" => "png",
        "c85" => "jpg",
        "ff0" => "tif",
        "695" => "gif",
        "69c" => "bmp",
        "a66" => "webp",
        "f98" => "psd",
        "aad" => "svg",
        "adf" => "pdf",
        "ff5" => "eps",
        "dea" => "dxf",
        "b2d" => "ai",
        "b2f" => "wmf",
        "aff" => "aff",
        "ff9" => "spr",
        "dfe" => "csv",
        "faf" => "html",
        "fff" => "txt",
        "a7e" => "docx",
        "a7f" => "xlsx",
        "a80" => "pptx",
        "a91" => "zip",
        _ => return None,
    })
}

/// The application this engine is in: the directory of the program, or
/// the one above if the program is in the application's hidden .engine
/// directory (where the broker looks first)
pub fn app_dir() -> Option<PathBuf> {
    let d = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if d.file_name().is_some_and(|n| n == ".engine") {
        return d.parent().map(|p| p.to_path_buf());
    }
    Some(d)
}

/// Another application's engine, of the same name as this one
/// (Engine-aarch64, Engine-x86_64), in the application `app` (such as
/// "!Trace") beside this one: in its .engine directory, or beside its !Run
pub fn engine_of(app: &str) -> Option<PathBuf> {
    let name = std::env::current_exe().ok()?.file_name()?.to_owned();
    let other = app_dir()?.parent()?.join(app);
    [other.join(".engine").join(&name), other.join(&name)].into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_types() {
        assert_eq!(leaf("/host/Docs/Photo,c85"), Leaf { name: "Photo".into(), ty: Some("c85".into()) });
        assert_eq!(leaf("/host/Docs/Letter.docx"), Leaf { name: "Letter.docx".into(), ty: None });
        assert_eq!(leaf("/host/Docs/Letter.docx").title(), "Letter/docx");
        assert_eq!(leaf("/host/A,B,C"), Leaf { name: "A,B,C".into(), ty: None });
        assert_eq!(ty("/x/y/Pic,B60"), Some("b60".into()));
        assert_eq!(ty("/x/y/Pic"), None);
        assert_eq!(extension("c85"), Some("jpg"));
    }
}
