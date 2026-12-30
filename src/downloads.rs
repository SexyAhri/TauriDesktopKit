//! 有上限的内存下载。宿主选择可信来源，负责校验内容并决定是否落盘。

use crate::tasks::{Task, TaskError};
use reqwest::{redirect::Policy, Client, StatusCode, Url};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadError {
    AlreadyStarted,
    Cancelled,
    InvalidUrl,
    Http(u16),
    Timeout,
    TooLarge,
    Network,
}

impl From<reqwest::Error> for DownloadError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else {
            Self::Network
        }
    }
}

/// 下载完整的 HTTP 200 响应。仅接受 HTTPS，不跟随重定向。
/// 调试构建另允许指定端口的 127.0.0.1 HTTP 测试源，且不用代理。
/// 连接超时 10 秒，完整请求超时 60 秒。重试时传入新任务。
pub async fn fetch(url: &str, max_bytes: u64, task: &Task) -> Result<Vec<u8>, DownloadError> {
    task.run(receive(url, max_bytes, task, Duration::from_secs(60)))
        .await
        .map_err(|error| match error {
            TaskError::AlreadyStarted => DownloadError::AlreadyStarted,
            TaskError::Cancelled => DownloadError::Cancelled,
            TaskError::Failed(error) => error,
        })
}

fn source(url: &str) -> Result<Url, DownloadError> {
    let url = Url::parse(url).map_err(|_| DownloadError::InvalidUrl)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(DownloadError::InvalidUrl);
    }
    match url.scheme() {
        "https" => Ok(url),
        #[cfg(debug_assertions)]
        "http" if url.host_str() == Some("127.0.0.1") && url.port().is_some() => Ok(url),
        _ => Err(DownloadError::InvalidUrl),
    }
}

async fn receive(
    url: &str,
    max_bytes: u64,
    task: &Task,
    timeout: Duration,
) -> Result<Vec<u8>, DownloadError> {
    let url = source(url)?;
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .redirect(Policy::none());
    let client = if url.scheme() == "https" {
        client.https_only(true)
    } else {
        client.no_proxy()
    };
    let mut response = client.build()?.get(url).send().await?;
    if response.status() != StatusCode::OK {
        return Err(DownloadError::Http(response.status().as_u16()));
    }
    let total = response.content_length();
    if total.is_some_and(|length| length > max_bytes) {
        return Err(DownloadError::TooLarge);
    }
    task.report(0, total);
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() as u64 > max_bytes - bytes.len() as u64 {
            return Err(DownloadError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
        if !task.report(bytes.len() as u64, total) {
            return Err(DownloadError::Cancelled);
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_rejects_credentials_and_unapproved_transports() {
        assert!(source("https://example.org/file").is_ok());
        for invalid in [
            "https://user:secret@example.org/file",
            "ftp://example.org/file",
            "file:///example",
            "http://example.org/file",
            "http://127.0.0.1/file",
            "http://localhost:1234/file",
            "http://127.0.0.2:1234/file",
        ] {
            assert_eq!(source(invalid), Err(DownloadError::InvalidUrl));
        }
        assert_eq!(
            source("http://127.0.0.1:1234/file").is_ok(),
            cfg!(debug_assertions)
        );
    }
}

#[cfg(all(test, debug_assertions))]
mod loopback_tests {
    use super::*;
    use crate::tasks::{Phase, Progress};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
    };

    // 保持连接直到客户端完成或取消，避免用 sleep 猜测下载进度。
    fn serve(response: &'static [u8]) -> (String, mpsc::Sender<()>) {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/sample", socket.local_addr().unwrap());
        let (finish, waiting) = mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = socket.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            stream.write_all(response).unwrap();
            let _ = waiting.recv_timeout(Duration::from_secs(10));
        });
        (url, finish)
    }

    #[tokio::test]
    async fn exact_size_and_unknown_length_both_report_actual_bytes() {
        for (response, total) in [
            (
                &b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"[..],
                Some(5),
            ),
            (
                &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhe\r\n3\r\nllo\r\n0\r\n\r\n"[..],
                None,
            ),
        ] {
            let task = Task::new();
            let (url, _finish) = serve(response);
            assert_eq!(fetch(&url, 5, &task).await.unwrap(), b"hello");
            assert_eq!(task.phase(), Phase::Succeeded);
            assert_eq!(task.progress(), Progress { received: 5, total });
            assert_eq!(
                fetch(&url, 5, &task).await,
                Err(DownloadError::AlreadyStarted)
            );
        }
    }

    #[tokio::test]
    async fn enforces_declared_and_streamed_limits_and_refuses_redirects() {
        for (response, error) in [
            (
                &b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n"[..],
                DownloadError::TooLarge,
            ),
            (
                &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n123\r\n3\r\n456\r\n0\r\n\r\n"[..],
                DownloadError::TooLarge,
            ),
            (
                &b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n"[..],
                DownloadError::Http(302),
            ),
            (
                &b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"[..],
                DownloadError::Http(404),
            ),
        ] {
            let task = Task::new();
            let (url, _finish) = serve(response);
            assert_eq!(fetch(&url, 5, &task).await, Err(error));
            assert_eq!(task.phase(), Phase::Failed);
            assert!(task.progress().received <= 5);
        }
    }

    #[tokio::test]
    async fn cancels_stalled_body_without_waiting_for_the_server() {
        let (url, _finish) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nabc");
        let task = Task::new();
        let mut updates = task.subscribe();
        let worker = task.clone();
        let download = tokio::spawn(async move { fetch(&url, 8, &worker).await });
        tokio::time::timeout(Duration::from_secs(5), async {
            updates
                .wait_for(|s| s.progress.received == 3)
                .await
                .unwrap();
            assert_eq!(task.progress().total, Some(8));
            assert!(task.cancel());
            assert_eq!(download.await.unwrap(), Err(DownloadError::Cancelled));
            assert_eq!(task.phase(), Phase::Cancelled);
            assert_eq!(task.progress().received, 3);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn timeout_reaches_body_reads() {
        let (url, _finish) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nabc");
        let task = Task::new();
        assert_eq!(
            task.run(receive(&url, 8, &task, Duration::from_millis(300)))
                .await,
            Err(TaskError::Failed(DownloadError::Timeout))
        );
        assert_eq!(task.phase(), Phase::Failed);
    }
}
