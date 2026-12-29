//! Local state uses private, non-link files and exclusive temporary replacements.
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

fn check_metadata(metadata: &std::fs::Metadata, directory: bool) -> std::io::Result<()> {
    let mut unsafe_path = metadata.file_type().is_symlink()
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        unsafe_path |= metadata.file_attributes() & 0x400 != 0;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        unsafe_path |=
            metadata.uid() != unsafe { libc::geteuid() } || (!directory && metadata.nlink() != 1);
    }
    if unsafe_path {
        return Err(std::io::Error::other(
            "local state path is not an owned non-link file or directory",
        ));
    }
    Ok(())
}

/// Make a folder that only this user can use, or check that it is one.
pub fn ensure_directory(path: &Path) -> std::io::Result<()> {
    let builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    match builder.create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    check_metadata(&std::fs::symlink_metadata(path)?, true)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A folder to use instead of `~/.punch`. Punch makes it private to this user.
pub(crate) const HOME_VARIABLE: &str = "PUNCH_HOME";

/// Where Punch keeps its state, or the logs in it.
pub fn state_directory(logs: bool) -> anyhow::Result<PathBuf> {
    let root = match std::env::var_os(HOME_VARIABLE).filter(|value| !value.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => dirs::home_dir()
            .ok_or_else(|| anyhow::anyhow!("home directory is unavailable"))?
            .join(".punch"),
    };
    ensure_directory(&root)?;
    if logs {
        let logs = root.join("logs");
        ensure_directory(&logs)?;
        Ok(logs)
    } else {
        Ok(root)
    }
}

pub(crate) fn open(path: &Path, create_new: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(create_new);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    check_metadata(&file.metadata()?, false)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

pub(crate) async fn lock(path: &Path) -> anyhow::Result<std::fs::File> {
    let file = match open(path, true) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => open(path, false)?,
        Err(error) => return Err(error.into()),
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) => {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                Err(error) => return Err(anyhow::anyhow!("local state lock failed: {error}")),
            }
        }
        Ok(())
    })
    .await??;
    Ok(file)
}

pub(crate) async fn read(path: &Path, limit: u64) -> anyhow::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let file = open(path, false)?;
    anyhow::ensure!(
        file.metadata()?.len() <= limit,
        "local state exceeds size limit"
    );
    let mut file = tokio::fs::File::from_std(file).take(limit + 1);
    let mut data = Vec::new();
    file.read_to_end(&mut data).await?;
    anyhow::ensure!(data.len() as u64 <= limit, "local state exceeds size limit");
    Ok(data)
}

/// Like [`read`], for callers that may block.
/// Read a file that is not longer than `limit`.
pub fn read_now(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    open(path, false)?.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(std::io::Error::other("local state exceeds size limit"));
    }
    Ok(data)
}

/// Like [`replace`], for callers that may block.
pub(crate) fn replace_now(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let write = || replace(path, bytes);
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => runtime.block_on(write()),
        Err(_) => tokio::runtime::Builder::new_current_thread()
            .build()?
            .block_on(write()),
    }
}

/// Write a file as a whole or not at all.
pub async fn replace(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing state directory"))?;
    ensure_directory(parent)?;
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => check_metadata(&metadata, false)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let temporary = parent.join(format!(".punch-{}.tmp", uuid::Uuid::new_v4()));
    let mut file = tokio::fs::File::from_std(open(&temporary, true)?);
    struct Temporary(PathBuf);
    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _temporary = Temporary(temporary.clone());
    let result = async {
        file.write_all(bytes).await?;
        file.sync_all().await?;
        drop(file);
        tokio::fs::rename(&temporary, path).await?;
        #[cfg(unix)]
        std::fs::File::open(parent)?.sync_all()?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(temporary).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn replacement_is_bounded_and_rejects_link_files() {
        let directory =
            std::env::temp_dir().join(format!("punch-private-{}", uuid::Uuid::new_v4()));
        ensure_directory(&directory).unwrap();
        let path = directory.join("state.json");
        replace(&path, b"one").await.unwrap();
        replace(&path, b"two").await.unwrap();
        assert_eq!(read(&path, 3).await.unwrap(), b"two");
        assert!(read(&path, 2).await.is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::{symlink, PermissionsExt};
            assert_eq!(
                std::fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            let link = directory.join("link");
            symlink(&path, &link).unwrap();
            assert!(replace(&link, b"changed").await.is_err());
            assert!(read(&link, 100).await.is_err());
            assert_eq!(read(&path, 3).await.unwrap(), b"two");
            let directory_link = directory.join("directory-link");
            symlink(&directory, &directory_link).unwrap();
            assert!(ensure_directory(&directory_link).is_err());
        }
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }
}
