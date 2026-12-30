use super::Picker;
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use tauri::{Runtime, WebviewWindow};
use windows::{
    core::{HRESULT, HSTRING, PCWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, RPC_E_CHANGED_MODE, WIN32_ERROR},
        Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileDialog,
            FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
            FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
        },
    },
};

pub(super) fn replace(path: &Path, pending: tempfile::TempPath) -> io::Result<()> {
    // keep 在 Windows 清除 FILE_ATTRIBUTE_TEMPORARY，并将失败清理责任交给此函数。
    let source = pending.keep().map_err(|error| error.error)?;
    // HSTRING 从 Path 原样复制 UTF-16。禁止忽略 ACL 或元数据合并错误。
    unsafe {
        ReplaceFileW(
            &HSTRING::from(path),
            &HSTRING::from(source.as_path()),
            PCWSTR::null(),
            REPLACE_FILE_FLAGS::default(),
            None,
            None,
        )
    }
    .map_err(|error| {
        let _ = std::fs::remove_file(source);
        match WIN32_ERROR::from_error(&error) {
            Some(code) => io::Error::from_raw_os_error(code.0 as i32),
            None => error.into(),
        }
    })
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // 同一个线程的每次成功初始化（包括 S_FALSE）均须配对释放。
        unsafe { CoUninitialize() };
    }
}

pub(super) fn choose<R: Runtime>(
    parent: &WebviewWindow<R>,
    picker: Picker,
    name: &str,
    extensions: &[&str],
) -> io::Result<Option<PathBuf>> {
    if name.contains('\0')
        || extensions.iter().any(|ext| {
            ext.is_empty() || ext.starts_with('.') || ext.contains(['\0', ';', '*', '?', '/', '\\'])
        })
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let owner = parent.hwnd().map_err(io::Error::other)?;
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if init == RPC_E_CHANGED_MODE {
        return Err(io::Error::other("请在独立的 STA 工作线程调用文件对话框"));
    }
    init.ok()?;
    let _apartment = Apartment;
    let (class, flags) = match picker {
        Picker::File => (FileOpenDialog, FOS_FILEMUSTEXIST),
        Picker::Folder => (FileOpenDialog, FOS_PICKFOLDERS),
        Picker::Save => (FileSaveDialog, FOS_OVERWRITEPROMPT),
    };

    // COM 接口在当前 STA 内使用并先于 Apartment 释放。筛选字符串保留至 Show 返回。
    unsafe {
        let dialog: IFileDialog = CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?
            | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST
            | FOS_NOCHANGEDIR
            | FOS_DONTADDTORECENT
            | flags;
        dialog.SetOptions(options)?;
        let pattern = HSTRING::from(format!("*.{}", extensions.join(";*.")));
        if let Some(first) = extensions.first() {
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: PCWSTR(pattern.as_ptr()),
                pszSpec: PCWSTR(pattern.as_ptr()),
            }])?;
            if matches!(picker, Picker::Save) {
                dialog.SetDefaultExtension(&HSTRING::from(*first))?;
            }
        }
        if !name.is_empty() {
            dialog.SetFileName(&HSTRING::from(name))?;
        }
        match dialog.Show(Some(owner)) {
            Err(error) if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => {
                return Ok(None)
            }
            result => result?,
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        // SIGDN_FILESYSPATH 返回由调用方释放的 UTF-16 路径，保留原始 Windows 码元。
        let owned = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(PathBuf::from(owned)))
    }
}
