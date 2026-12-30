//! 单次异步任务。调用方决定在哪个运行时启动，以及何时取消。

use std::future::Future;
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Pending,
    Running,
    Succeeded,
    Cancelled,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub received: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub progress: Progress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskError<E> {
    AlreadyStarted,
    Cancelled,
    Failed(E),
}

impl<E> TaskError<E> {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AlreadyStarted => "task.started",
            Self::Cancelled => "task.cancelled",
            Self::Failed(_) => "task.failed",
        }
    }
}

impl<E: std::fmt::Display> std::fmt::Display for TaskError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl<E: std::error::Error + 'static> std::error::Error for TaskError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Failed(error) => Some(error),
            _ => None,
        }
    }
}

/// 所有克隆共享同一次执行。重试时创建新句柄，以免旧任务更新新任务的状态。
#[derive(Clone, Debug)]
pub struct Task {
    state: watch::Sender<Snapshot>,
}

impl Default for Task {
    fn default() -> Self {
        Self::new()
    }
}

impl Task {
    pub fn new() -> Self {
        Self {
            state: watch::Sender::new(Snapshot::default()),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        *self.state.borrow()
    }

    pub fn phase(&self) -> Phase {
        self.snapshot().phase
    }

    pub fn progress(&self) -> Progress {
        self.snapshot().progress
    }

    /// 订阅最新快照，连续更新可能合并。读取时复制快照，避免持有借用跨越 await。
    pub fn subscribe(&self) -> watch::Receiver<Snapshot> {
        self.state.subscribe()
    }

    /// 使用累计值。未开始、已结束、进度倒退或超过总量时返回 false。
    pub fn report(&self, received: u64, total: Option<u64>) -> bool {
        self.state.send_if_modified(|state| {
            if state.phase != Phase::Running
                || received < state.progress.received
                || total.is_some_and(|limit| received > limit)
            {
                return false;
            }
            state.progress = Progress { received, total };
            true
        })
    }

    /// 首次取消成功时立即进入终态。保留最后一次报告的进度。
    pub fn cancel(&self) -> bool {
        self.state.send_if_modified(|state| {
            if !matches!(state.phase, Phase::Pending | Phase::Running) {
                return false;
            }
            state.phase = Phase::Cancelled;
            true
        })
    }

    fn transition(&self, from: Phase, to: Phase) -> bool {
        self.state.send_if_modified(|state| {
            if state.phase != from {
                return false;
            }
            state.phase = to;
            true
        })
    }

    /// 在当前异步上下文中运行可取消的工作。取消会丢弃工作 future。
    /// 已派发的阻塞任务、子进程和已提交的外部写入仍由调用方负责终止或回滚。
    pub async fn run<T, E>(
        &self,
        work: impl Future<Output = Result<T, E>>,
    ) -> Result<T, TaskError<E>> {
        if !self.transition(Phase::Pending, Phase::Running) {
            return Err(match self.phase() {
                Phase::Cancelled => TaskError::Cancelled,
                _ => TaskError::AlreadyStarted,
            });
        }
        let _guard = Running(self);
        let mut updates = self.subscribe();
        let result = tokio::select! {
            biased;
            _ = updates.wait_for(|state| state.phase == Phase::Cancelled) => {
                return Err(TaskError::Cancelled);
            }
            result = work => result,
        };
        let phase = if result.is_ok() {
            Phase::Succeeded
        } else {
            Phase::Failed
        };
        // 结果与取消同时就绪时，已经接受的取消优先。
        if !self.transition(Phase::Running, phase) {
            return Err(TaskError::Cancelled);
        }
        result.map_err(TaskError::Failed)
    }
}

// 宿主中止外层 future 时也结束任务，避免观察者永远看到 Running。
struct Running<'a>(&'a Task);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, ready};

    #[tokio::test]
    async fn reports_shared_progress_and_finishes_once() {
        let task = Task::new();
        let mut updates = task.subscribe();
        let worker = task.clone();
        let result = task
            .run(async {
                assert!(worker.report(4, Some(8)));
                assert!(!worker.report(3, Some(8)));
                assert!(!worker.report(9, Some(8)));
                assert_eq!(updates.borrow_and_update().progress.received, 4);
                assert!(worker.report(8, Some(8)));
                Ok::<_, ()>("done")
            })
            .await;
        assert_eq!(result, Ok("done"));
        updates.changed().await.unwrap();
        assert_eq!(updates.borrow().phase, Phase::Succeeded);
        assert_eq!(worker.progress().received, 8);
        assert!(!task.cancel());
        assert!(!worker.report(10, None));
        assert_eq!(
            task.run(ready(Ok::<_, ()>(()))).await,
            Err(TaskError::AlreadyStarted)
        );
    }

    #[tokio::test]
    async fn returns_original_failure_and_honors_accepted_cancellation() {
        let failed = Task::new();
        assert_eq!(
            failed.run(ready(Err::<(), _>("disk"))).await,
            Err(TaskError::Failed("disk"))
        );
        assert_eq!(failed.phase(), Phase::Failed);
        let cancelled = Task::new();
        let result = cancelled
            .run(async {
                assert!(cancelled.cancel());
                Ok::<_, ()>(42)
            })
            .await;
        assert_eq!(result, Err(TaskError::Cancelled));
        assert!(!cancelled.cancel());
        let queued = Task::new();
        assert!(queued.cancel());
        assert_eq!(
            queued.run(pending::<Result<(), ()>>()).await,
            Err(TaskError::Cancelled)
        );
    }

    #[tokio::test]
    async fn aborting_the_worker_releases_observers() {
        let task = Task::new();
        let worker = task.clone();
        let mut updates = task.subscribe();
        let handle = tokio::spawn(async move { worker.run(pending::<Result<(), ()>>()).await });
        updates.changed().await.unwrap();
        assert_eq!(task.phase(), Phase::Running);
        handle.abort();
        assert!(handle.await.unwrap_err().is_cancelled());
        assert_eq!(task.phase(), Phase::Cancelled);
    }
}
