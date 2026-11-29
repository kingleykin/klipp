//! Small filesystem helpers that keep Klipp's files private to the current user.

use std::path::Path;

use crate::{Error, Result};

/// Creates `dir` (and parents) if missing. A directory created here gets mode 0700
/// on Unix; existing directories are left alone, since they may be shared on purpose.
pub(crate) fn create_private_dir(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| Error::io(dir, e))?;
    }
    Ok(())
}

/// Makes sure `path` exists with mode 0600 on Unix (creating it empty if needed).
pub(crate) fn make_private_file(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => restrict_if_exists(path),
            Err(e) => Err(Error::io(path, e)),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Sets mode 0600 on `path` if it exists (Unix only).
pub(crate) fn restrict_if_exists(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(meta) if meta.permissions().mode() & 0o077 != 0 => {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                    .map_err(|e| Error::io(path, e))
            }
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io(path, e)),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Makes sure `dir` exists, is a real directory (not a symlink), belongs to the
/// current user and is private (0700). Used for sockets in shared places like
/// `/tmp`, where another user could otherwise create the path first.
pub(crate) fn ensure_owned_private_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        match std::fs::DirBuilder::new().mode(0o700).create(dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Error::io(dir, e)),
        }
        let meta = std::fs::symlink_metadata(dir).map_err(|e| Error::io(dir, e))?;
        // Our uid is the owner of our home directory.
        let home = directories::BaseDirs::new().ok_or(Error::NoHome)?;
        let me = std::fs::metadata(home.home_dir())
            .map_err(|e| Error::io(home.home_dir(), e))?
            .uid();
        if !meta.is_dir() || meta.uid() != me || meta.permissions().mode() & 0o077 != 0 {
            return Err(Error::io(
                dir,
                std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "exists but is not a private directory owned by you",
                ),
            ));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}
