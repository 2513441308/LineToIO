//! 桌面端日志运行：配置筛选、文本 / JSON 输出、有界队列、后台轮转写入与多实例槽位。
//!
//! 界面线程只做事件提取、格式化和入队；写盘、轮转与旧档清理都在后台线程。
//! 日志用于本机排障，不记录文本、路径、文档内容或凭据。

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use lineto_log::{CapturedEvent, FieldValue, format_json, format_text, utc_timestamp};
use tracing::level_filters::LevelFilter;
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

/// 每文件上限：4 MiB。
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// 每个槽位保留当前文件加两份旧档。
pub const MAX_FILES: usize = 3;
/// 旧日志保留天数。
pub const RETENTION_DAYS: u64 = 7;
/// 最多并行实例数，每个实例独占一个槽位。
pub const MAX_SLOTS: u32 = 4;
/// 普通事件队列容量；告警与错误另有预留容量。
pub const QUEUE_CAPACITY: usize = 1024;
pub const WARN_RESERVE: usize = 64;
/// 写入失败后的重试间隔。
const RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// 正常退出时排空队列的时间上限。
const DRAIN_LIMIT: Duration = Duration::from_millis(500);

/// 输出格式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
}

/// 模块级别筛选：默认级别加按 target 前缀覆盖。
#[derive(Clone, Debug)]
pub struct Filter {
    default: LevelFilter,
    targets: Vec<(String, LevelFilter)>,
}

impl Filter {
    pub fn default_info() -> Self {
        Self {
            default: LevelFilter::INFO,
            targets: Vec::new(),
        }
    }

    /// 解析 `LINETO_LOG`：`off`、`debug`，或逗号分隔的 `ui=debug,engine=info`。
    /// 无法识别的项忽略，保持默认级别。
    pub fn parse(spec: &str) -> Self {
        let mut filter = Self::default_info();
        let mut saw_default = false;
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match part.split_once('=') {
                Some((target, level)) => {
                    if let Some(level) = parse_level(level) {
                        filter
                            .targets
                            .push((target.trim().to_ascii_lowercase(), level));
                    }
                }
                None => {
                    if let Some(level) = parse_level(part) {
                        if !saw_default {
                            filter.default = level;
                            filter.targets.clear();
                            saw_default = true;
                        } else {
                            filter.default = level;
                        }
                    }
                }
            }
        }
        // 更长的前缀优先，保证 `lineto_ui` 覆盖 `ui`。
        filter.targets.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        filter
    }

    pub fn allows(&self, target: &str, level: Level) -> bool {
        let limit = self
            .targets
            .iter()
            .find(|(prefix, _)| {
                let target = target.to_ascii_lowercase();
                target == *prefix
                    || target.starts_with(&format!("{prefix}::"))
                    || target.starts_with(&format!("{prefix}_"))
            })
            .map_or(self.default, |(_, level)| *level);
        level <= limit
    }

    pub fn max_level(&self) -> LevelFilter {
        self.targets
            .iter()
            .map(|(_, level)| *level)
            .fold(self.default, |a, b| if a >= b { a } else { b })
    }
}

fn parse_level(text: &str) -> Option<LevelFilter> {
    match text.trim().to_ascii_lowercase().as_str() {
        "off" => Some(LevelFilter::OFF),
        "error" => Some(LevelFilter::ERROR),
        "warn" | "warning" => Some(LevelFilter::WARN),
        "info" => Some(LevelFilter::INFO),
        "debug" => Some(LevelFilter::DEBUG),
        "trace" => Some(LevelFilter::TRACE),
        _ => None,
    }
}

/// 运行参数。正式启动由环境变量决定，测试直接构造。
#[derive(Clone, Debug)]
pub struct Config {
    pub dir: PathBuf,
    pub format: Format,
    pub filter: Filter,
    pub max_bytes: u64,
    pub max_files: usize,
    pub retention: Duration,
    pub slots: u32,
    pub capacity: usize,
    pub reserve: usize,
}

impl Config {
    pub fn from_env() -> Option<Self> {
        let dir = log_dir()?;
        let format = match std::env::var("LINETO_LOG_FORMAT") {
            Ok(value) if value.trim().eq_ignore_ascii_case("json") => Format::Json,
            _ => Format::Text,
        };
        let filter = std::env::var("LINETO_LOG")
            .map(|spec| Filter::parse(&spec))
            .unwrap_or_else(|_| Filter::default_info());
        Some(Self {
            dir,
            format,
            filter,
            max_bytes: MAX_FILE_BYTES,
            max_files: MAX_FILES,
            retention: Duration::from_secs(RETENTION_DAYS * 24 * 3600),
            slots: MAX_SLOTS,
            capacity: QUEUE_CAPACITY,
            reserve: WARN_RESERVE,
        })
    }
}

/// 正式日志目录：Windows 为 `%LOCALAPPDATA%\LineToIO\logs`，可用 `LINETO_LOG_DIR` 覆盖。
pub fn log_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LINETO_LOG_DIR").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(dir);
        if path.is_absolute() {
            return Some(path);
        }
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join("LineToIO").join("logs"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|p| p.join(".local").join("state"))
            })
            .filter(|p| p.is_absolute())
            .map(|p| p.join("lineto").join("logs"))
    }
}

struct Queue {
    lines: VecDeque<String>,
    shutdown: bool,
}

/// 有界队列与丢弃计数，界面线程与后台线程共享。
struct Sink {
    queue: Mutex<Queue>,
    ready: Condvar,
    dropped: AtomicU64,
    capacity: usize,
    reserve: usize,
}

impl Sink {
    fn new(capacity: usize, reserve: usize) -> Self {
        Self {
            queue: Mutex::new(Queue {
                lines: VecDeque::new(),
                shutdown: false,
            }),
            ready: Condvar::new(),
            dropped: AtomicU64::new(0),
            capacity,
            reserve,
        }
    }

    /// 尝试入队。队列满时告警与错误占用预留容量，普通事件直接丢弃并计数。
    fn push(&self, line: String, urgent: bool) {
        let limit = self.capacity + if urgent { self.reserve } else { 0 };
        let Ok(mut queue) = self.queue.lock() else {
            return;
        };
        if queue.shutdown || queue.lines.len() >= limit {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        queue.lines.push_back(line);
        self.ready.notify_one();
    }

    fn take_dropped(&self) -> u64 {
        self.dropped.swap(0, Ordering::Relaxed)
    }
}

/// 当前持有的日志槽位；释放时排空并停止后台线程。
pub struct LogGuard {
    sink: Option<Arc<Sink>>,
    worker: Option<JoinHandle<()>>,
}

impl LogGuard {
    /// 未启用或降级时的空句柄。
    pub fn disabled() -> Self {
        Self {
            sink: None,
            worker: None,
        }
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        if let Some(sink) = &self.sink
            && let Ok(mut queue) = sink.queue.lock()
        {
            queue.shutdown = true;
            sink.ready.notify_all();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// 接收 tracing 事件：筛选、提取允许字段、格式化并入队。
struct LogLayer {
    sink: Option<Arc<Sink>>,
    format: Format,
    filter: Filter,
}

impl LogLayer {
    fn format(&self, event: &CapturedEvent) -> String {
        let timestamp = utc_timestamp();
        match self.format {
            Format::Text => format_text(event, &timestamp),
            Format::Json => format_json(event, &timestamp),
        }
    }

    fn push(&self, sink: &Sink, event: &CapturedEvent) {
        // 上次有丢弃时，先补报一条丢弃计数，再写当前事件。
        let dropped = sink.take_dropped();
        if dropped > 0 {
            let report = CapturedEvent {
                seq: lineto_log::next_seq(),
                level: Level::WARN,
                target: "app".to_owned(),
                fields: vec![
                    (
                        "event".to_owned(),
                        FieldValue::Str("log.dropped".to_owned()),
                    ),
                    ("count".to_owned(), FieldValue::U64(dropped)),
                ],
            };
            sink.push(self.format(&report), true);
        }
        let urgent = event.level <= Level::WARN;
        sink.push(self.format(event), urgent);
    }
}

impl<S> Layer<S> for LogLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn enabled(&self, metadata: &Metadata<'_>, _ctx: Context<'_, S>) -> bool {
        self.filter.allows(metadata.target(), *metadata.level())
    }

    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let Some(sink) = &self.sink else {
            return;
        };
        let captured = lineto_log::capture_event(event);
        self.push(sink, &captured);
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(self.filter.max_level())
    }
}

/// 初始化日志：安装全局收集器并启动后台写入线程。
/// 目录不可用、槽位已满或初始化失败时只降级日志，应用照常启动。
pub fn init() -> LogGuard {
    let Some(config) = Config::from_env() else {
        return LogGuard::disabled();
    };
    let filter = config.filter.clone();
    let format = config.format;
    match start_writer(&config) {
        Some((sink, worker)) => {
            let layer = LogLayer {
                sink: Some(Arc::clone(&sink)),
                format,
                filter,
            };
            let subscriber = tracing_subscriber::registry::Registry::default().with(layer);
            if tracing::subscriber::set_global_default(subscriber).is_err() {
                return LogGuard::disabled();
            }
            LogGuard {
                sink: Some(sink),
                worker: Some(worker),
            }
        }
        None => {
            // 无法取得槽位：安装一个只做筛选、不落盘的收集器，保持降级可见。
            let layer = LogLayer {
                sink: None,
                format,
                filter,
            };
            let subscriber = tracing_subscriber::registry::Registry::default().with(layer);
            let _ = tracing::subscriber::set_global_default(subscriber);
            LogGuard::disabled()
        }
    }
}

use tracing_subscriber::layer::SubscriberExt;

/// 取得一个空闲槽位并启动后台写入线程；目录或槽位不可用时返回 None。
fn start_writer(config: &Config) -> Option<(Arc<Sink>, JoinHandle<()>)> {
    let (slot, lock) = acquire_slot(&config.dir, config.slots)?;
    cleanup_unlocked_slots(&config.dir, config.slots, slot, config.retention);
    let sink = Arc::new(Sink::new(config.capacity, config.reserve));
    let writer_config = WriterConfig {
        dir: config.dir.clone(),
        slot,
        format: config.format,
        max_bytes: config.max_bytes,
        max_files: config.max_files,
        retention: config.retention,
    };
    let worker_sink = Arc::clone(&sink);
    let worker = std::thread::Builder::new()
        .name("lineto-log".into())
        .spawn(move || {
            run_writer(writer_config, lock, worker_sink);
        })
        .ok()?;
    Some((sink, worker))
}

fn slot_lock_path(dir: &Path, slot: u32) -> PathBuf {
    dir.join(format!("lineto-{slot}.lock"))
}

fn slot_log_path(dir: &Path, slot: u32, index: usize) -> PathBuf {
    if index == 0 {
        dir.join(format!("lineto-{slot}.log"))
    } else {
        dir.join(format!("lineto-{slot}.{index}.log"))
    }
}

/// 依次尝试槽位锁，拿到第一个空闲槽位；锁文件句柄随写入线程存活。
fn acquire_slot(dir: &Path, slots: u32) -> Option<(u32, File)> {
    std::fs::create_dir_all(dir).ok()?;
    for slot in 0..slots {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(slot_lock_path(dir, slot))
            .ok()?;
        if lock.try_lock().is_ok() {
            return Some((slot, lock));
        }
    }
    None
}

/// 启动时清理其他空闲槽位的过期旧档；仍被其他实例持有的槽位留给其自身清理。
fn cleanup_unlocked_slots(dir: &Path, slots: u32, own: u32, retention: Duration) {
    for slot in 0..slots {
        if slot == own {
            continue;
        }
        let Ok(lock) = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(slot_lock_path(dir, slot))
        else {
            continue;
        };
        if lock.try_lock().is_ok() {
            cleanup_expired(dir, slot, retention, SystemTime::now());
        }
    }
}

/// 删除某个槽位超过保留期的旧档（当前文件与 `.1.log`、`.2.log`）。
fn cleanup_expired(dir: &Path, slot: u32, retention: Duration, now: SystemTime) {
    for index in 0..MAX_FILES {
        let path = slot_log_path(dir, slot, index);
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        let Ok(age) = now.duration_since(modified) else {
            continue;
        };
        if age > retention {
            let _ = std::fs::remove_file(&path);
        }
    }
}

struct WriterConfig {
    dir: PathBuf,
    slot: u32,
    format: Format,
    max_bytes: u64,
    max_files: usize,
    retention: Duration,
}

/// 后台线程：取队列、写文件、按大小轮转、清理自己的过期旧档，写入失败时限速重试。
fn run_writer(config: WriterConfig, _lock: File, sink: Arc<Sink>) {
    let mut state = WriterState::new(config);
    let mut pending: VecDeque<String> = VecDeque::new();
    let mut retry_at: Option<Instant> = None;
    let mut drain_deadline: Option<Instant> = None;
    let max_pending = sink.capacity + sink.reserve;
    let mut hint_shown = false;

    loop {
        let (shutdown, incoming) = {
            let Ok(mut queue) = sink.queue.lock() else {
                return;
            };
            while queue.lines.is_empty() && !queue.shutdown {
                let Ok((guard, _)) = sink.ready.wait_timeout(queue, Duration::from_millis(100))
                else {
                    return;
                };
                queue = guard;
            }
            let shutdown = queue.shutdown;
            let lines: VecDeque<String> = queue.lines.drain(..).collect();
            (shutdown, lines)
        };
        pending.extend(incoming);
        // 待写缓冲同样有界：写入长期失败时丢最旧的记录，避免内存无限增长。
        while pending.len() > max_pending {
            pending.pop_front();
            sink.dropped.fetch_add(1, Ordering::Relaxed);
        }
        if shutdown && drain_deadline.is_none() {
            drain_deadline = Some(Instant::now() + DRAIN_LIMIT);
        }

        let now = Instant::now();
        if retry_at.is_none_or(|at| now >= at) {
            while let Some(line) = pending.front() {
                match state.write(line) {
                    Ok(()) => {
                        pending.pop_front();
                        retry_at = None;
                    }
                    Err(()) => {
                        if !hint_shown {
                            hint_shown = true;
                            // 只给一条脱敏提示，不包含路径或系统错误原文。
                            eprintln!("[lineto-log] 日志写入失败，已限速重试，应用继续运行");
                        }
                        retry_at = Some(Instant::now() + RETRY_INTERVAL);
                        break;
                    }
                }
            }
        }

        if let Some(deadline) = drain_deadline {
            if pending.is_empty() || Instant::now() >= deadline {
                return;
            }
            if retry_at.is_some_and(|at| at > Instant::now()) {
                std::thread::sleep(Duration::from_millis(20));
            }
            continue;
        }
        if let Some(at) = retry_at {
            let now = Instant::now();
            if at > now {
                std::thread::sleep((at - now).min(Duration::from_millis(50)));
            }
        }
    }
}

/// 单槽位文件状态：当前文件、已写字节数、轮转与清理。
struct WriterState {
    config: WriterConfig,
    file: Option<File>,
    size: u64,
}

impl WriterState {
    fn new(config: WriterConfig) -> Self {
        Self {
            config,
            file: None,
            size: 0,
        }
    }

    fn open(&mut self) -> Result<(), ()> {
        if self.file.is_some() {
            return Ok(());
        }
        let path = slot_log_path(&self.config.dir, self.config.slot, 0);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|_| ())?;
        self.size = file.metadata().map(|m| m.len()).unwrap_or(0);
        self.file = Some(file);
        Ok(())
    }

    fn write(&mut self, line: &str) -> Result<(), ()> {
        self.open()?;
        let bytes = line.len() as u64 + 1;
        if self.size > 0 && self.size + bytes > self.config.max_bytes {
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Err(());
        };
        let mut payload = String::with_capacity(line.len() + 1);
        payload.push_str(line);
        payload.push('\n');
        match file
            .write_all(payload.as_bytes())
            .and_then(|()| file.flush())
        {
            Ok(()) => {
                self.size += payload.len() as u64;
                Ok(())
            }
            Err(_) => {
                // 写入失败时丢弃句柄，下次重试重新打开，避免半行残留继续累积。
                self.file = None;
                Err(())
            }
        }
    }

    fn rotate(&mut self) -> Result<(), ()> {
        // Windows 下必须先关闭当前句柄再改名。
        self.file = None;
        let dir = self.config.dir.clone();
        let slot = self.config.slot;
        let keep = self.config.max_files.max(1);
        // 最旧的档位在改名时被覆盖，只保留当前文件和 `keep - 1` 份旧档。
        for index in (1..keep.saturating_sub(1)).rev() {
            let from = slot_log_path(&dir, slot, index);
            let to = slot_log_path(&dir, slot, index + 1);
            if from.exists() {
                let _ = std::fs::rename(&from, &to);
            }
        }
        if keep > 1 {
            let current = slot_log_path(&dir, slot, 0);
            let first = slot_log_path(&dir, slot, 1);
            let _ = std::fs::rename(&current, &first);
        } else {
            let _ = std::fs::remove_file(slot_log_path(&dir, slot, 0));
        }
        self.size = 0;
        self.open()?;
        cleanup_expired(&dir, slot, self.config.retention, SystemTime::now());
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "lineto-log-test-{}-{tag}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("临时目录");
        dir
    }

    fn config(dir: PathBuf, max_bytes: u64) -> Config {
        Config {
            dir,
            format: Format::Text,
            filter: Filter::parse("debug"),
            max_bytes,
            max_files: 3,
            retention: Duration::from_secs(7 * 24 * 3600),
            slots: 4,
            capacity: 16,
            reserve: 4,
        }
    }

    fn line(tag: &str) -> String {
        format!("2026-12-22T00:00:00.000Z INFO ui test.event v=1 seq=1 session=000000000000 {tag}")
    }

    #[test]
    fn filter_parses_default_targets_and_off() {
        assert!(Filter::parse("info").allows("ui", Level::INFO));
        assert!(!Filter::parse("info").allows("ui", Level::DEBUG));
        assert!(Filter::parse("ui=debug").allows("ui", Level::DEBUG));
        assert!(!Filter::parse("ui=debug").allows("engine", Level::DEBUG));
        assert!(Filter::parse("ui=debug").allows("engine", Level::INFO));
        assert!(!Filter::parse("off").allows("ui", Level::ERROR));
        assert!(!Filter::parse("ui=off").allows("ui", Level::ERROR));
        assert!(Filter::parse("ui=debug,engine=warn").allows("engine", Level::WARN));
        assert!(!Filter::parse("ui=debug,engine=warn").allows("engine", Level::INFO));
    }

    #[test]
    fn rotation_keeps_current_and_two_old_files_within_limit() {
        let dir = temp_dir("rotate");
        let mut state = WriterState::new(WriterConfig {
            dir: dir.clone(),
            slot: 0,
            format: Format::Text,
            max_bytes: 300,
            max_files: 3,
            retention: Duration::from_secs(3600),
        });
        for index in 0..40 {
            state
                .write(&line(&format!("{index:04} padding-padding-padding")))
                .expect("写入");
        }
        drop(state);
        let files: Vec<_> = (0..4)
            .map(|index| slot_log_path(&dir, 0, index))
            .filter(|path| path.exists())
            .collect();
        assert_eq!(files.len(), 3, "只保留当前文件和两份旧档：{files:?}");
        for path in &files {
            let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            assert!(len <= 300, "{} 超过上限：{len}", path.display());
        }
        let current = std::fs::read_to_string(slot_log_path(&dir, 0, 0)).expect("当前文件");
        assert!(current.contains("0039"), "当前文件应保留最新记录");
        let oldest = std::fs::read_to_string(slot_log_path(&dir, 0, 2)).expect("最旧旧档");
        assert!(!oldest.contains("0039"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_old_files_are_removed_and_fresh_ones_kept() {
        let dir = temp_dir("expire");
        std::fs::write(slot_log_path(&dir, 1, 0), "old").expect("写入");
        std::fs::write(slot_log_path(&dir, 1, 1), "old").expect("写入");
        cleanup_expired(
            &dir,
            1,
            Duration::ZERO,
            SystemTime::now() + Duration::from_secs(1),
        );
        assert!(!slot_log_path(&dir, 1, 0).exists());
        assert!(!slot_log_path(&dir, 1, 1).exists());

        std::fs::write(slot_log_path(&dir, 2, 0), "fresh").expect("写入");
        cleanup_expired(&dir, 2, Duration::from_secs(3600), SystemTime::now());
        assert!(slot_log_path(&dir, 2, 0).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_failure_is_retried_and_does_not_stop_logging() {
        let dir = temp_dir("retry");
        let blocked = dir.join("blocked");
        // 用目录占住日志文件路径，首次打开必然失败。
        let occupied = slot_log_path(&blocked, 0, 0);
        std::fs::create_dir_all(&occupied).expect("占位目录");
        let mut state = WriterState::new(WriterConfig {
            dir: blocked.clone(),
            slot: 0,
            format: Format::Text,
            max_bytes: 1024,
            max_files: 3,
            retention: Duration::from_secs(3600),
        });
        assert!(
            state.write(&line("first")).is_err(),
            "路径被目录占用时应失败"
        );
        std::fs::remove_dir(&occupied).expect("移除占位");
        state.write(&line("second")).expect("恢复后写入成功");
        drop(state);
        let text = std::fs::read_to_string(slot_log_path(&blocked, 0, 0)).expect("读取日志");
        assert!(text.contains("second"));
        assert!(!text.contains("first"), "失败的首条记录不应留下半行");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slots_are_exclusive_and_extra_instances_degrade() {
        let dir = temp_dir("slots");
        let mut held = Vec::new();
        for slot in 0..4 {
            let (got, lock) = acquire_slot(&dir, 4).expect("槽位");
            assert_eq!(got, slot, "按顺序取得空闲槽位");
            held.push(lock);
        }
        assert!(acquire_slot(&dir, 4).is_none(), "超过实例上限应降级");
        drop(held.pop());
        let (again, _lock) = acquire_slot(&dir, 4).expect("释放后可复用");
        assert_eq!(again, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_queue_drops_normal_events_but_reserves_warn_and_reports_count() {
        let sink = Sink::new(2, 1);
        sink.push("normal-1".into(), false);
        sink.push("normal-2".into(), false);
        sink.push("normal-3".into(), false);
        assert_eq!(sink.take_dropped(), 1, "普通事件超限被丢弃并计数");
        sink.push("warn-1".into(), true);
        sink.push("warn-2".into(), true);
        assert_eq!(sink.take_dropped(), 1, "告警预留容量用尽后也计数");
        let queue = sink.queue.lock().expect("队列");
        assert_eq!(queue.lines.len(), 3);
        assert_eq!(queue.lines.back().map(String::as_str), Some("warn-1"));
    }

    #[test]
    fn writer_flushes_and_drains_on_shutdown() {
        let dir = temp_dir("drain");
        let cfg = config(dir.clone(), 4096);
        let (sink, worker) = start_writer(&cfg).expect("启动写入线程");
        let layer = LogLayer {
            sink: Some(Arc::clone(&sink)),
            format: Format::Json,
            filter: Filter::parse("info"),
        };
        for index in 0..5_u64 {
            let event = CapturedEvent {
                seq: lineto_log::next_seq(),
                level: Level::INFO,
                target: "ui".into(),
                fields: vec![
                    ("event".into(), FieldValue::Str("test.event".into())),
                    ("op".into(), FieldValue::U64(index)),
                ],
            };
            layer.push(&sink, &event);
        }
        {
            let mut queue = sink.queue.lock().expect("队列");
            queue.shutdown = true;
            sink.ready.notify_all();
        }
        worker.join().expect("线程退出");
        let text = std::fs::read_to_string(slot_log_path(&dir, 0, 0)).expect("日志文件");
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 5, "退出前应排空全部记录: {text}");
        assert!(
            lines
                .iter()
                .all(|line| line.starts_with('{') && line.contains("\"event\":\"test.event\""))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_count_is_reported_as_warn_event_on_next_push() {
        let sink = Arc::new(Sink::new(4, 0));
        let layer = LogLayer {
            sink: Some(Arc::clone(&sink)),
            format: Format::Text,
            filter: Filter::parse("info"),
        };
        // 先塞满队列再丢一条普通事件。
        for _ in 0..4 {
            sink.push("filler".into(), false);
        }
        let event = CapturedEvent {
            seq: 1,
            level: Level::DEBUG,
            target: "ui".into(),
            fields: vec![("event".into(), FieldValue::Str("drop.test".into()))],
        };
        layer.push(&sink, &event);
        assert_eq!(sink.dropped.load(Ordering::Relaxed), 1);
        // 清空队列后下一条事件前应补报丢弃计数。
        {
            let mut queue = sink.queue.lock().expect("队列");
            queue.lines.clear();
        }
        layer.push(&sink, &event);
        let queue = sink.queue.lock().expect("队列");
        let lines: Vec<_> = queue.lines.iter().cloned().collect();
        assert!(lines[0].contains("WARN app log.dropped"), "{lines:?}");
        assert!(lines[0].contains("count=1"), "{lines:?}");
        assert!(lines[1].contains("DEBUG ui drop.test"), "{lines:?}");
    }
}
