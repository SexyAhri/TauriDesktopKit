//! 显式操作 Windows Unicode 文本剪贴板，不监听、不缓存内容。

use std::io;

/// 按 UTF-8 字节数限长。无文本格式时返回 NotFound，占用时返回 WouldBlock。
#[cfg(windows)]
pub fn read_text(max_bytes: usize) -> io::Result<String> {
    native::read(max_bytes)
}

/// 用一份完整文本替换剪贴板，拒绝会使 Windows 提前截断文本的 NUL。
#[cfg(windows)]
pub fn write_text(text: &str) -> io::Result<()> {
    native::write(text)
}

#[cfg(not(windows))]
pub fn read_text(_: usize) -> io::Result<String> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
pub fn write_text(_: &str) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(any(windows, test))]
fn decode(words: impl IntoIterator<Item = u16>, max_bytes: usize) -> io::Result<String> {
    let mut text = String::new();
    for item in char::decode_utf16(words) {
        let ch = item.map_err(|_| io::ErrorKind::InvalidData)?;
        if ch == '\0' {
            return Ok(text);
        }
        if ch.len_utf8() > max_bytes - text.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        text.push(ch);
    }
    Err(io::ErrorKind::InvalidData.into())
}

#[cfg(windows)]
mod native {
    use super::{decode, io};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{GlobalFree, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
                OpenClipboard, SetClipboardData,
            },
            Memory::{
                GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
            },
            Ole::CF_UNICODETEXT,
        },
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
    };

    const FORMAT: u32 = CF_UNICODETEXT as u32;

    struct Clipboard(HWND);

    impl Clipboard {
        fn open(owner: HWND) -> io::Result<Self> {
            if unsafe { OpenClipboard(owner) } == 0 {
                if !owner.is_null() {
                    unsafe { DestroyWindow(owner) };
                }
                return Err(io::ErrorKind::WouldBlock.into());
            }
            Ok(Self(owner))
        }
    }

    impl Drop for Clipboard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
                if !self.0.is_null() {
                    DestroyWindow(self.0);
                }
            }
        }
    }

    // 仅借用已打开的剪贴板或本模块分配的活动 HGLOBAL。
    unsafe fn read_block(handle: HGLOBAL, max_bytes: usize) -> io::Result<String> {
        let bytes = unsafe { GlobalSize(handle) };
        if !(2..=isize::MAX as usize).contains(&bytes) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let ptr = unsafe { GlobalLock(handle) }.cast::<u16>();
        if ptr.is_null() {
            return Err(io::Error::last_os_error());
        }
        // 块末尾可能有填充。只读取终止符或长度限额以内的完整 UTF-16 单元。
        let words = (0..bytes / 2).map(|index| unsafe { ptr.add(index).read() });
        let result = decode(words, max_bytes);
        unsafe { GlobalUnlock(handle) };
        result
    }

    pub(super) fn read(max_bytes: usize) -> io::Result<String> {
        let _clipboard = Clipboard::open(null_mut())?;
        if unsafe { IsClipboardFormatAvailable(FORMAT) } == 0 {
            return Err(io::ErrorKind::NotFound.into());
        }
        let handle = unsafe { GetClipboardData(FORMAT) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        unsafe { read_block(handle, max_bytes) }
    }

    struct PendingText(HGLOBAL);

    impl PendingText {
        fn new(text: &str) -> io::Result<Self> {
            if text.contains('\0') {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let words: Vec<u16> = text.encode_utf16().chain([0]).collect();
            let bytes = std::mem::size_of_val(words.as_slice());
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let block = Self(handle);
            let data = unsafe { GlobalLock(handle) }.cast::<u16>();
            if data.is_null() {
                return Err(io::Error::last_os_error());
            }
            unsafe {
                data.copy_from_nonoverlapping(words.as_ptr(), words.len());
                GlobalUnlock(handle);
            }
            Ok(block)
        }
    }

    impl Drop for PendingText {
        fn drop(&mut self) {
            unsafe { GlobalFree(self.0) };
        }
    }

    pub(super) fn write(text: &str) -> io::Result<()> {
        let block = PendingText::new(text)?;
        // EmptyClipboard 需要有效的本进程所有者。使用当前线程的消息窗口，避免借用前台窗口。
        let owner = unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if owner.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _clipboard = Clipboard::open(owner)?;
        if unsafe { EmptyClipboard() } == 0
            || unsafe { SetClipboardData(FORMAT, block.0) }.is_null()
        {
            return Err(io::Error::last_os_error());
        }
        // SetClipboardData 成功后，系统接管这块内存。
        std::mem::forget(block);
        Ok(())
    }

    #[cfg(test)]
    #[test]
    fn unicode_blocks_round_trip_without_opening_the_clipboard() -> io::Result<()> {
        for sample in ["", "纯文本\r\n🪟", "ASCII"] {
            let block = PendingText::new(sample)?;
            assert_eq!(unsafe { read_block(block.0, sample.len()) }?, sample);
        }
        assert!(
            matches!(PendingText::new("a\0b"), Err(e) if e.kind() == io::ErrorKind::InvalidInput)
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_counts_utf8_bytes_and_stops_at_terminator() {
        let words = "字🪟\0尾".encode_utf16();
        assert_eq!(decode(words.clone(), 7).unwrap(), "字🪟");
        assert_eq!(
            decode(words, 6).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
        assert_eq!(decode([0], 0).unwrap(), "");
    }

    #[test]
    fn malformed_or_unterminated_data_is_rejected() {
        for words in [&[0xd800, 0][..], &[0xdc00, 0], &[65], &[]] {
            assert_eq!(
                decode(words.iter().copied(), 16).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn unsupported_on_other_platforms() {
        assert_eq!(
            read_text(16).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(
            write_text("x").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }
}
