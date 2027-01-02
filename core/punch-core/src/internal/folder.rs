//! Whole folders: which paths are safe, and what is told about them.
//!
//! An offer says only the name, the size, the number of files and the riskiest
//! of them. The list follows on the direct connection. Every path in it is
//! checked, and that it fits what the person agreed to, before anything is
//! created.

use super::safety::{self, RiskLevel};
use super::transfer::{is_punchs_own, validate_portable_filename, TransferMeta};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MAX_FOLDER_FILES: usize = 10_000;
/// Folders in a folder. Without this, 10,000 paths could need 300,000 of them.
const MAX_INNER_FOLDERS: usize = 10_000;
/// In one offer. More would not fit in an invitation.
pub const MAX_FOLDERS: usize = 10;
const MAX_DEPTH: usize = 32;
/// Of one path below the folder, in bytes.
const MAX_PATH: usize = 512;
/// How many of the riskiest files are named.
const EXAMPLES: usize = 3;
/// The longest list that the limits above allow is smaller.
pub(crate) const MAX_LIST: usize = 10 * 1024 * 1024;

/// What a person gets to know about a folder before saying yes. The receiver
/// checks it against the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderMeta {
    pub files: u32,
    /// Inside of it, on every level.
    pub folders: u32,
    /// Paths of the riskiest files, with the worst one first. Of those without a
    /// known risk, first the ones that always need a question.
    pub riskiest: Vec<String>,
}

impl FolderMeta {
    fn of<'a>(files: impl Iterator<Item = &'a str>, empty: impl Iterator<Item = &'a str>) -> Self {
        let mut folders = HashSet::new();
        for path in empty {
            folders.extend(parents(path).chain([path]));
        }
        let paths = files.inspect(|path| folders.extend(parents(path)));
        let mut all: Vec<_> = paths.map(|it| (safety::classify_path(it), it)).collect();
        all.sort_by_cached_key(|(risk, path)| {
            (std::cmp::Reverse(*risk), safety::is_plain(path), *path)
        });
        Self {
            files: u32::try_from(all.len()).unwrap_or(u32::MAX),
            folders: u32::try_from(folders.len()).unwrap_or(u32::MAX),
            riskiest: all[..all.len().min(EXAMPLES)]
                .iter()
                .map(|(_, path)| path.to_string())
                .collect(),
        }
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.files as usize <= MAX_FOLDER_FILES
                && self.folders as usize <= MAX_INNER_FOLDERS
                && self.riskiest.len() == EXAMPLES.min(self.files as usize),
            "invalid description of a folder"
        );
        check_paths(self.riskiest.iter().map(String::as_str), std::iter::empty())
    }

    /// See [`safety::is_plain`].
    pub(crate) fn is_plain(&self) -> bool {
        self.files > 0 && self.riskiest.iter().all(|path| safety::is_plain(path))
    }

    pub(crate) fn risk(&self) -> RiskLevel {
        self.riskiest
            .iter()
            .map(|path| safety::classify_path(path))
            .max()
            .unwrap_or(RiskLevel::Low)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FolderEntry {
    /// Below the folder, with `/` in between on every system.
    pub path: String,
    pub size: u64,
    pub sha512: String,
}

/// Everything in a folder. Its hash is the fingerprint of the folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FolderList {
    pub files: Vec<FolderEntry>,
    /// Folders with nothing in them.
    pub empty: Vec<String>,
}

impl FolderList {
    /// Read what another device sent, and refuse all of it if any part is not
    /// safe or not what was announced.
    pub fn read(bytes: &[u8], announced: &TransferMeta) -> anyhow::Result<Self> {
        let strange = || anyhow::anyhow!("the other device sent an invalid list of a folder");
        let list: Self = serde_json::from_slice(bytes).map_err(|_| strange())?;
        let folder = announced.folder.as_ref().ok_or_else(strange)?;
        anyhow::ensure!(
            list.files.len() + list.empty.len() <= MAX_FOLDER_FILES,
            strange()
        );
        check_paths(
            list.files.iter().map(|it| it.path.as_str()),
            list.empty.iter().map(String::as_str),
        )?;
        for file in &list.files {
            file.meta().validate()?;
        }
        let size = list
            .files
            .iter()
            .try_fold(0u64, |sum, it| sum.checked_add(it.size));
        // The person was told the names of the riskiest files, so there must be
        // none that is riskier than those. Raise `VERSION` in `peer.rs` when the
        // lists of risks change, or two versions disagree about honest folders.
        let paths: HashSet<_> = list.files.iter().map(|it| it.path.as_str()).collect();
        let own = list.describe();
        let risks = |it: &FolderMeta| {
            let mut all: Vec<_> = it
                .riskiest
                .iter()
                .map(|it| safety::classify_path(it))
                .collect();
            all.sort();
            all
        };
        anyhow::ensure!(
            size == Some(announced.total_size)
                && (own.files, own.folders) == (folder.files, folder.folders)
                && folder.riskiest.iter().all(|it| paths.contains(it.as_str()))
                && risks(&own) == risks(folder),
            "the folder is not what the other device announced"
        );
        Ok(list)
    }

    /// Whether everything in it is what may come without a question. An offer
    /// names only a few files, so this is checked again with the whole list.
    pub fn is_plain(&self) -> bool {
        let empty = |it: &String| it.split('/').all(safety::is_plain_folder);
        self.files.iter().all(|it| safety::is_plain(&it.path)) && self.empty.iter().all(empty)
    }

    pub fn describe(&self) -> FolderMeta {
        FolderMeta::of(
            self.files.iter().map(|it| it.path.as_str()),
            self.empty.iter().map(String::as_str),
        )
    }
}

impl FolderEntry {
    /// The file on its own, with only the last part of its path.
    pub fn meta(&self) -> TransferMeta {
        let name = self.path.rsplit('/').next().unwrap_or_default();
        TransferMeta::new(name.into(), self.size, self.sha512.clone())
    }

    /// Where it belongs. Only for a path that was checked.
    pub fn place(&self, folder: &Path) -> PathBuf {
        below(folder, &self.path)
    }
}

/// `path` has been checked, so every part of it is an ordinary name.
pub(crate) fn below(folder: &Path, path: &str) -> PathBuf {
    path.split('/')
        .fold(folder.to_path_buf(), |all, part| all.join(part))
}

/// Every folder on the way to something, the outer ones first.
pub(crate) fn parents(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(end, _)| &path[..end])
}

pub(crate) fn check_folder_name(name: &str) -> anyhow::Result<()> {
    validate_portable_filename(name)?;
    // Windows opens `x.{21EC2020-…}` as something else than a folder.
    anyhow::ensure!(
        !(name.ends_with('}') && name.contains(".{")),
        "a folder has a name with a special meaning"
    );
    Ok(())
}

/// A name for the folder with the files of a person, who can call themselves
/// whatever they like.
pub fn name_for(person: &str) -> String {
    let allowed = |it: char| !matches!(it, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
    let name = person.chars().map(|it| match allowed(it) {
        true => it,
        false => '_',
    });
    let name: String = name.collect();
    // A dot at the start hides it on many systems, and Windows drops one at the end.
    let name = name.trim_matches(['.', ' ']);
    match check_folder_name(name) {
        Ok(()) => name.into(),
        Err(_) => "Guest".into(),
    }
}

/// All paths of a folder have to be safe on every system, whatever it is that
/// runs here, and must not overlap.
fn check_paths<'a>(
    files: impl Iterator<Item = &'a str>,
    empty: impl Iterator<Item = &'a str>,
) -> anyhow::Result<()> {
    // Windows and macOS take `Photo` and `photo` for the same.
    let folded = |path: &str| {
        path.split('/')
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join("/")
    };
    let mut folders: HashMap<String, &str> = HashMap::new();
    let mut names = HashSet::new();
    let mut enter = |path: &'a str| -> anyhow::Result<()> {
        let name = path.rsplit('/').next().unwrap_or_default();
        check_folder_name(name)?;
        let same = *folders.entry(folded(path)).or_insert(path) == path;
        anyhow::ensure!(same, "two folders differ only in upper and lower case");
        anyhow::ensure!(
            folders.len() <= MAX_INNER_FOLDERS,
            "it has more than {MAX_INNER_FOLDERS} folders inside"
        );
        Ok(())
    };
    let shape = |path: &str| {
        anyhow::ensure!(
            path.len() <= MAX_PATH && path.split('/').count() <= MAX_DEPTH,
            "a path in the folder is too long"
        );
        Ok(())
    };
    for path in files {
        shape(path)?;
        validate_portable_filename(path.rsplit('/').next().unwrap_or_default())?;
        parents(path).try_for_each(&mut enter)?;
        anyhow::ensure!(
            names.insert(folded(path)),
            "two files differ only in upper and lower case"
        );
    }
    for path in empty {
        shape(path)?;
        parents(path).chain([path]).try_for_each(&mut enter)?;
    }
    anyhow::ensure!(
        !names.iter().any(|it| folders.contains_key(it)),
        "a file and a folder have the same name"
    );
    Ok(())
}

/// Opens a file for reading, from its start. Called more than once.
pub type Opener = Arc<dyn Fn() -> std::io::Result<File> + Send + Sync>;

/// One file of a [`Folder`].
#[derive(Clone)]
pub struct FolderFile {
    /// Below the folder, with `/` in between.
    pub path: String,
    pub size: u64,
    pub open: Opener,
}

/// A folder to send. It is opened again, file by file, when it is sent.
#[derive(Clone)]
pub struct Folder {
    name: String,
    files: Arc<Vec<FolderFile>>,
    empty: Arc<Vec<String>>,
    left_out: u32,
}

impl std::fmt::Debug for Folder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Folder")
            .field("name", &self.name)
            .field("files", &self.files.len())
            .finish()
    }
}

impl Folder {
    /// For systems where Punch gets files without a path. `left_out` counts what
    /// cannot be sent, to tell the person.
    pub fn new(
        name: impl Into<String>,
        mut files: Vec<FolderFile>,
        empty: Vec<String>,
        left_out: u32,
    ) -> anyhow::Result<Self> {
        let name = name.into();
        anyhow::ensure!(
            files.len() + empty.len() <= MAX_FOLDER_FILES,
            "{name} has more than {MAX_FOLDER_FILES} files; pack it into an archive first"
        );
        check_folder_name(&name)
            .and_then(|()| {
                check_paths(
                    files.iter().map(|it| it.path.as_str()),
                    empty.iter().map(String::as_str),
                )
            })
            .with_context(|| format!("cannot send {name:?}"))?;
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self {
            name,
            files: Arc::new(files),
            empty: Arc::new(empty),
            left_out,
        })
    }

    /// Look at everything below `path`. Links are never followed: one could lead
    /// to files that nobody meant to send.
    pub async fn scan(path: PathBuf) -> anyhow::Result<Self> {
        tokio::task::spawn_blocking(move || scan(&path)).await?
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Links, special files and unfinished transfers in it, which are not sent.
    pub fn left_out(&self) -> u32 {
        self.left_out
    }

    pub(crate) fn files(&self) -> &[FolderFile] {
        &self.files
    }

    pub(crate) fn empty(&self) -> &[String] {
        &self.empty
    }

    /// What is known before the files are read. The checksum is empty.
    pub fn preview(&self) -> TransferMeta {
        let size = self
            .files
            .iter()
            .fold(0u64, |sum, it| sum.saturating_add(it.size));
        let mut meta = TransferMeta::new(self.name.clone(), size, String::new());
        meta.folder = Some(FolderMeta::of(
            self.files.iter().map(|it| it.path.as_str()),
            self.empty.iter().map(String::as_str),
        ));
        meta
    }
}

fn scan(path: &Path) -> anyhow::Result<Folder> {
    // `.` has no name of its own.
    let path = std::path::absolute(path)?;
    let path = match path.file_name() {
        Some(_) if !path.ends_with("..") => path,
        _ => std::fs::canonicalize(&path)?,
    };
    let name = path.file_name().context("a whole drive cannot be sent")?;
    let name = name.to_str().context("the folder has an unreadable name")?;
    let (files, empty, left_out) = walk(&path, name)?;
    Folder::new(name, files, empty, left_out)
}

/// The files and empty folders in `path`, and how many things were left out.
fn walk(path: &Path, name: &str) -> anyhow::Result<(Vec<FolderFile>, Vec<String>, u32)> {
    let (mut files, mut empty, mut left_out) = (vec![], vec![], 0);
    let mut rest = vec![(path.to_path_buf(), String::new())];
    let mut seen = 0;
    while let Some((folder, inside)) = rest.pop() {
        let mut anything = false;
        let entries = std::fs::read_dir(&folder)
            .with_context(|| format!("Could not open: {}", folder.display()))?;
        for entry in entries {
            let entry = entry?;
            seen += 1;
            anyhow::ensure!(
                seen <= 2 * MAX_FOLDER_FILES,
                "{name} has more than {MAX_FOLDER_FILES} files; pack it into an archive first"
            );
            let its = entry.file_name();
            let its = its
                .to_str()
                .with_context(|| format!("a name in {} is unreadable", folder.display()))?;
            let about = std::fs::symlink_metadata(entry.path())?;
            if is_punchs_own(its) || is_link(&about) || !(about.is_file() || about.is_dir()) {
                left_out += 1;
                continue;
            }
            anything = true;
            let below = match inside.is_empty() {
                true => its.to_string(),
                false => format!("{inside}/{its}"),
            };
            let check = match about.is_dir() {
                true => check_folder_name(its),
                false => validate_portable_filename(its),
            };
            check.with_context(|| format!("cannot send {below:?}"))?;
            anyhow::ensure!(
                below.len() <= MAX_PATH && below.split('/').count() <= MAX_DEPTH,
                "{name} has a path that is too long: {below}"
            );
            if about.is_dir() {
                rest.push((entry.path(), below));
                continue;
            }
            let place = entry.path();
            files.push(FolderFile {
                path: below,
                size: about.len(),
                open: Arc::new(move || super::transfer::open_no_follow(&place, true, false, false)),
            });
        }
        if !anything && !inside.is_empty() {
            empty.push(inside);
        }
    }
    Ok((files, empty, left_out))
}

/// Whether as many files and folders are below `path` as there should be. Two
/// names can be the same to a file system in more ways than Punch knows. Names
/// are not compared, because some Macs store them in another form. May block.
pub(crate) fn is_complete(path: &Path, list: &FolderList) -> anyhow::Result<bool> {
    let (files, empty, left_out) = walk(path, "the folder")?;
    let there = FolderMeta::of(
        files.iter().map(|it| it.path.as_str()),
        empty.iter().map(String::as_str),
    );
    let wanted = list.describe();
    Ok(left_out == 0 && (there.files, there.folders) == (wanted.files, wanted.folders))
}

/// Delete what an interrupted transfer left in its work folder, except `keep`.
/// May block.
pub(crate) fn remove_leftovers(work: &Path, keep: &HashSet<PathBuf>) -> anyhow::Result<()> {
    let mut rest = vec![work.to_path_buf()];
    while let Some(folder) = rest.pop() {
        for entry in std::fs::read_dir(&folder)? {
            let place = entry?.path();
            // The last save of a transfer that was stopped may still run.
            let gone = |it: &std::io::Error| it.kind() == std::io::ErrorKind::NotFound;
            let about = match std::fs::symlink_metadata(&place) {
                Err(error) if gone(&error) => continue,
                about => about?,
            };
            let name = place.file_name().unwrap_or_default().to_string_lossy();
            if is_real_folder(&about) {
                rest.push(place);
            } else if is_punchs_own(&name) && !keep.contains(&place) {
                match std::fs::remove_file(&place) {
                    Err(error) if gone(&error) => {}
                    removed => removed?,
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn is_real_folder(about: &std::fs::Metadata) -> bool {
    about.is_dir() && !is_link(about)
}

/// Make this folder if it is not there. Fails if something else is.
pub(crate) fn make_folder(path: &Path) -> anyhow::Result<()> {
    match std::fs::create_dir(path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let about = std::fs::symlink_metadata(path)?;
            anyhow::ensure!(is_real_folder(&about), "receive work path is not a folder");
            Ok(())
        }
        made => made.context("a folder cannot be created"),
    }
}

fn is_link(about: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        if about.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    about.file_type().is_symlink()
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn fuzz_list(data: &[u8]) {
    if let Ok(list) = serde_json::from_slice::<FolderList>(data) {
        let mut meta = TransferMeta::new("folder".into(), 0, String::new());
        meta.folder = Some(list.describe());
        if let Ok(list) = FolderList::read(data, &meta) {
            let root = Path::new("root");
            assert!(list.files.iter().all(|it| {
                let place = it.place(root);
                let mut parts = place.strip_prefix(root).unwrap().components();
                parts.all(|part| matches!(part, std::path::Component::Normal(_)))
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(paths: &[&str]) -> FolderList {
        let files = paths.iter().map(|path| FolderEntry {
            path: path.to_string(),
            size: 1,
            sha512: "0".repeat(super::super::hash::LENGTH),
        });
        FolderList {
            files: files.collect(),
            empty: vec![],
        }
    }

    fn announced(list: &FolderList) -> TransferMeta {
        let size = list.files.iter().map(|it| it.size).sum();
        let mut meta = TransferMeta::new(
            "folder".into(),
            size,
            "0".repeat(super::super::hash::LENGTH),
        );
        meta.folder = Some(list.describe());
        meta
    }

    fn read(list: &FolderList, announced: &TransferMeta) -> anyhow::Result<FolderList> {
        FolderList::read(&serde_json::to_vec(list).unwrap(), announced)
    }

    #[test]
    fn the_folder_of_a_person_is_safe_whatever_they_call_themselves() {
        let names = [
            ("Ann Lee", "Ann Lee"),
            ("../../etc", "_.._etc"),
            ("a/b\\c:d", "a_b_c_d"),
            (".hidden.", "hidden"),
            ("CON", "Guest"),
            ("nul.txt", "Guest"),
            ("..", "Guest"),
            ("x.punch_done", "Guest"),
            ("x.{21EC2020-3AEA-1069-A2DD-08002B30309D}", "Guest"),
        ];
        for (person, folder) in names {
            assert_eq!(name_for(person), folder);
            check_folder_name(&name_for(person)).unwrap();
        }
    }

    #[test]
    fn ordinary_folders_are_read() {
        let mut ordinary = list(&["a.txt", "b/a.txt", "b/c/Zoë 東京.txt", ".hidden/x"]);
        ordinary.empty = vec!["nothing".into(), "b/nothing".into()];
        let meta = announced(&ordinary);
        meta.validate().unwrap();
        assert_eq!(read(&ordinary, &meta).unwrap(), ordinary);
        let nothing = list(&[]);
        assert!(read(&nothing, &announced(&nothing)).is_ok());
    }

    #[test]
    fn no_path_leaves_the_folder() {
        let deep = ["a"; MAX_DEPTH + 1].join("/");
        let long = format!("{}/{}", "a".repeat(255), "b/".repeat(130) + "c");
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../x",
            "a/..",
            "./x",
            "a//x",
            "a/",
            "C:/x",
            "C:x",
            "a\\..\\x",
            "\\\\server\\x",
            "NUL",
            "a/con.txt",
            "aux/x",
            "a./x",
            "a /x",
            "x:stream",
            "a/x\n",
            "a/\u{202e}x",
            "a/x.punch_partial",
            "x.punch_partial/a",
            "a.{21EC2020-3AEA-1069-A2DD-08002B30309D}/x",
            &deep,
            &long,
        ] {
            let bad_list = list(&["ok.txt", bad]);
            // Whatever was announced, and also if it was announced honestly.
            assert!(read(&bad_list, &announced(&bad_list)).is_err(), "{bad:?}");
            let mut empty = list(&["ok.txt"]);
            empty.empty = vec![bad.into()];
            assert!(read(&empty, &announced(&empty)).is_err(), "folder {bad:?}");
        }
    }

    #[test]
    fn nothing_is_there_twice() {
        for bad in [
            ["a.txt", "a.txt"],
            ["a.txt", "A.TXT"],
            ["é.txt", "É.txt"],
            ["b/a.txt", "B/c.txt"],
            ["a", "a/b"],
            ["a/b", "A"],
        ] {
            let bad = list(&bad);
            assert!(read(&bad, &announced(&bad)).is_err());
        }
    }

    #[test]
    fn a_short_list_cannot_make_countless_folders() {
        let inside = "/x".repeat(MAX_DEPTH - 2);
        let mut hollow = list(&[]);
        hollow.empty = (0..400).map(|it| format!("{it}{inside}")).collect();
        assert!(read(&hollow, &announced(&hollow)).is_err());
        hollow.empty.truncate(300);
        assert!(read(&hollow, &announced(&hollow)).is_ok());
    }

    #[test]
    fn a_folder_has_to_be_what_was_announced() {
        let harmless = list(&["a.txt", "b.txt"]);
        let more = list(&["a.txt", "b.txt", "c.txt"]);
        let program = list(&["a.txt", "b.exe"]);
        assert!(read(&more, &announced(&harmless)).is_err());
        assert!(read(&program, &announced(&harmless)).is_err());
        let mut larger = harmless.clone();
        larger.files[0].size = 2;
        assert!(read(&larger, &announced(&harmless)).is_err());
        let mut lies = announced(&harmless);
        lies.folder.as_mut().unwrap().riskiest = vec!["x.exe".into(), "y.exe".into()];
        assert!(read(&harmless, &lies).is_err());
        // One program is named, and the others are not.
        let programs = list(&["a.txt", "b.txt", "c.exe", "d.exe", "e.exe"]);
        let mut fewer = announced(&programs);
        fewer.folder.as_mut().unwrap().riskiest =
            vec!["c.exe".into(), "a.txt".into(), "b.txt".into()];
        fewer.validate().unwrap();
        assert!(read(&programs, &fewer).is_err());
        let mut hollow = harmless.clone();
        hollow.empty = vec!["x/y/z".into()];
        assert_eq!(hollow.describe().folders, 3);
        assert!(read(&hollow, &announced(&harmless)).is_err());
        larger.files[0].size = u64::MAX;
        assert!(read(&larger, &announced(&harmless)).is_err());
    }

    #[test]
    fn what_comes_without_a_question_is_named_first_if_it_needs_one() {
        let about = |paths: &[&str]| announced(&list(paths));
        assert!(about(&["a.jpg", "b/c.txt"]).is_plain());
        let hidden = about(&["a.jpg", "b.jpg", "c.jpg", "d.jpg", "z.pdf"]);
        assert!(!hidden.is_plain());
        assert_eq!(hidden.folder.unwrap().riskiest[0], "z.pdf");
        for path in [
            "a.exe",
            "a",
            ".a.jpg",
            "a.jpg/b",
            "x{1}/a.jpg",
            ".x/a.jpg",
            "p/CMakeLists.txt",
            "p/CMakeLi\u{17f}ts.txt",
            "a\u{fe0f}.jpg",
            "x\u{e0100}/a.jpg",
            "a.m\u{212a}v",
        ] {
            assert!(!about(&["a.txt", path]).is_plain(), "{path}");
        }
        // Whoever lies about it is found out with the list.
        let mut whole = list(&["a.jpg", "z.pdf"]);
        assert!(!whole.is_plain());
        whole.files.pop();
        assert!(whole.is_plain());
        whole.empty.push(".git".into());
        assert!(!whole.is_plain());
    }

    #[test]
    fn the_riskiest_file_counts() {
        let risk = |paths: &[&str]| announced(&list(paths)).risk();
        assert_eq!(risk(&["a.txt", "b.jpg"]), RiskLevel::Low);
        assert_eq!(risk(&["a.txt", "b.zip"]), RiskLevel::Medium);
        assert_eq!(risk(&["a.txt", "deep/down/c.exe"]), RiskLevel::High);
        // A program that looks like a folder, and settings that start programs.
        assert_eq!(risk(&["Photos.app/a.txt"]), RiskLevel::High);
        assert_eq!(risk(&[".git/a.txt"]), RiskLevel::High);
        // A file can point to such a folder, and a Mac ignores or replaces
        // some letters.
        for sly in [
            ".git",
            "a/.GIT",
            ".g\u{200b}it/a.txt",
            ".v\u{17f}code/a.txt",
        ] {
            assert_eq!(risk(&[sly]), RiskLevel::High, "{sly:?}");
        }
        assert_eq!(risk(&[".other/a.txt"]), RiskLevel::Medium);
        let many = list(&["a.txt", "z.exe", "b.zip", "c.txt", "d.txt"]).describe();
        assert_eq!(many.riskiest, ["z.exe", "b.zip", "a.txt"]);
        let mut named = announced(&list(&["a.txt"]));
        named.filename = "Photos.app".into();
        assert_eq!(named.risk(), RiskLevel::High);
    }

    #[tokio::test]
    async fn links_and_unfinished_files_are_left_out() {
        let root = std::env::temp_dir().join(format!("punch-scan-{}", uuid::Uuid::new_v4()));
        let folder = root.join("photos");
        std::fs::create_dir_all(folder.join("summer/empty")).unwrap();
        std::fs::write(folder.join("summer/a.jpg"), b"a").unwrap();
        std::fs::write(folder.join("b.jpg.0123.punch_partial"), b"b").unwrap();
        std::fs::write(root.join("secret"), b"secret").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, folder.join("up")).unwrap();
            std::os::unix::fs::symlink(root.join("secret"), folder.join("s")).unwrap();
        }
        // Anybody can make this kind of link on Windows.
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([folder.join("up"), root.clone()])
            .output()
            .unwrap()
            .status
            .success());
        let found = Folder::scan(folder.clone()).await.unwrap();
        let paths: Vec<_> = found.files().iter().map(|it| it.path.as_str()).collect();
        assert_eq!(paths, ["summer/a.jpg"]);
        assert_eq!(found.empty(), ["summer/empty"]);
        assert_eq!(found.left_out(), if cfg!(unix) { 3 } else { 2 });
        assert_eq!(found.preview().total_size, 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
