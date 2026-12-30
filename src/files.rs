//! 只处理宿主选定的本地路径。对话框的扩展名筛选是界面提示，宿主负责校验实际路径。
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tauri::{Runtime, WebviewWindow};
use tempfile::NamedTempFile;

#[cfg(windows)]
mod native;

enum Picker {
    File,
    Folder,
    Save,
}

#[cfg(windows)]
use native::choose;

#[cfg(not(windows))]
fn choose<R: Runtime>(
    _: &WebviewWindow<R>,
    _: Picker,
    _: &str,
    _: &[&str],
) -> io::Result<Option<PathBuf>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// 在阻塞工作线程上打开原生文件选择器。扩展名不带点，空列表表示全部文件。
/// 用户取消返回 `Ok(None)`。仅 Windows 支持原生对话框。
pub fn pick_file<R: Runtime>(
    parent: &WebviewWindow<R>,
    extensions: &[&str],
) -> io::Result<Option<PathBuf>> {
    choose(parent, Picker::File, "", extensions)
}

/// 在阻塞工作线程上选择一个文件夹。用户取消返回 `Ok(None)`。
pub fn pick_folder<R: Runtime>(parent: &WebviewWindow<R>) -> io::Result<Option<PathBuf>> {
    choose(parent, Picker::Folder, "", &[])
}

/// 在阻塞工作线程上选择保存位置，由系统确认覆盖。仅返回选定路径，不写入文件。
/// 未输入后缀时默认使用第一个扩展名。取消返回 `Ok(None)`。
pub fn save_file<R: Runtime>(
    parent: &WebviewWindow<R>,
    name: &str,
    extensions: &[&str],
) -> io::Result<Option<PathBuf>> {
    choose(parent, Picker::Save, name, extensions)
}

/// 读取普通文件的 UTF-8 内容。限制按原始字节计算，剥离开头的 UTF-8 BOM，拒绝 NUL。
pub fn read_text(path: &Path, max_bytes: usize) -> io::Result<String> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if metadata.len() > max_bytes as u64 {
        return Err(io::ErrorKind::FileTooLarge.into());
    }

    // 文件在读取时可能继续增长，只多读一个字节以区分刚好达到上限和超限。
    let mut bytes = Vec::new();
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    if bytes.contains(&0) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if bytes.starts_with(b"\xef\xbb\xbf") {
        bytes.drain(..3);
    }
    String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// 在已有目录中写完临时文件并同步。新建时禁止覆盖并发创建的同名文件。
/// 调用方应在覆盖前获得确认。Windows 通过 ReplaceFileW 合并目标文件的权限。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let replacing = match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => true,
        Ok(_) => return Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    let mut pending = NamedTempFile::new_in(dir)?;
    pending.write_all(bytes)?;
    pending.as_file().sync_all()?;
    // ReplaceFileW 要独占打开替换文件，先关闭临时句柄。
    commit(path, pending.into_temp_path(), replacing)
}

fn commit(path: &Path, pending: tempfile::TempPath, replacing: bool) -> io::Result<()> {
    if !replacing {
        return pending.persist_noclobber(path).map_err(|error| error.error);
    }
    #[cfg(windows)]
    {
        native::replace(path, pending)
    }
    #[cfg(not(windows))]
    {
        pending.persist(path).map_err(|error| error.error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn utf8_limit_includes_bom_and_preserves_newlines() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("笔记.md");
        let text = "\u{feff}春风\r\n🌱";
        write_atomic(&file, text.as_bytes())?;
        assert_eq!(read_text(&file, text.len())?, "春风\r\n🌱");
        assert_eq!(
            read_text(&file, text.len() - 1).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
        write_atomic(&file, b"")?;
        assert_eq!(read_text(&file, 0)?, "");
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn binary_and_malformed_text_are_rejected_without_modification() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("invalid.txt");
        for bytes in [b"a\0b".as_slice(), b"\xff\xfe", b"\xe5\x8f"] {
            fs::write(&file, bytes)?;
            assert_eq!(
                read_text(&file, 16).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read(&file)?, bytes);
        }
        Ok(())
    }

    #[test]
    fn missing_directory_is_not_created() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("missing/file.txt");
        assert!(write_atomic(&path, b"sample").is_err());
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn new_file_commit_preserves_concurrent_creation() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("same.txt");
        let pending = NamedTempFile::new_in(root.path())?.into_temp_path();
        fs::write(&file, b"concurrent")?;
        assert_eq!(
            commit(&file, pending, false).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&file)?, b"concurrent");
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn replace_preserves_creation_time_and_clears_temporary_flag() -> io::Result<()> {
        use std::{
            ffi::OsString,
            os::windows::{
                ffi::OsStringExt,
                fs::{FileTimesExt, MetadataExt},
            },
            time::{Duration, UNIX_EPOCH},
        };
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_TEMPORARY;

        let root = tempfile::tempdir()?;
        // Windows 路径允许未配对的 UTF-16 代理码元，不可通过有损 UTF-8 转换。
        let file = root.path().join(OsString::from_wide(&[0x41, 0xd800, 0x42]));
        write_atomic(&file, b"before")?;
        let created = UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        File::options()
            .write(true)
            .open(&file)?
            .set_times(fs::FileTimes::new().set_created(created))?;
        let original = file.metadata()?.created()?;
        write_atomic(&file, b"after")?;
        let updated = file.metadata()?;
        assert_eq!(fs::read(&file)?, b"after");
        assert_eq!(updated.created()?, original);
        assert_eq!(updated.file_attributes() & FILE_ATTRIBUTE_TEMPORARY.0, 0);
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn failed_replace_preserves_locked_file_and_cleans_up() -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir()?;
        let file = root.path().join("locked.txt");
        fs::write(&file, b"original")?;
        let lock = File::options().read(true).share_mode(0).open(&file)?;
        assert!(write_atomic(&file, b"new").is_err());
        drop(lock);
        assert_eq!(fs::read(&file)?, b"original");
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }
}
