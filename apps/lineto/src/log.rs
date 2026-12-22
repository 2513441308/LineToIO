//! 桌面端日志运行：配置筛选、文本 / JSON 输出、有界队列、后台轮转写入与多实例槽位。
//!
//! 界面线程只做事件提取、格式化和入队；写盘、轮转与旧档清理都在后台线程。
//! 日志用于本机排障，不记录文本、路径、文档内容或凭据。

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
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

impl Format {
    fn parse(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("json") {
            Self::Json
        } else {
            Self::Text
        }
    }

    pub fn from_env() -> Self {
        std::env::var("LINETO_LOG_FORMAT").map_or(Self::Text, |value| Self::parse(&value))
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Json => "json",
        }
    }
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
                        filter.default = level;
                    }
                }
            }
        }
        // 更长的前缀优先，保证 `lineto_ui` 覆盖 `ui`。
        filter
            .targets
            .sort_by_key(|entry| std::cmp::Reverse(entry.0.len()));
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
    pub fn from_env(format: Format, filter: Filter) -> Option<Self> {
        let dir = log_dir()?;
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
    lines: VecDeque<LogLine>,
    shutdown: bool,
}

struct LogLine {
    text: String,
    urgent: bool,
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
        let Ok(mut queue) = self.queue.lock() else {
            return;
        };
        self.enqueue(&mut queue, line, urgent);
    }

    fn enqueue(&self, queue: &mut Queue, line: String, urgent: bool) {
        let limit = self.capacity + if urgent { self.reserve } else { 0 };
        if queue.shutdown || (!urgent && queue.lines.len() >= limit) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if queue.lines.len() >= limit {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            let Some(index) = queue.lines.iter().position(|line| !line.urgent) else {
                return;
            };
            queue.lines.remove(index);
        }
        queue.lines.push_back(LogLine { text: line, urgent });
        self.ready.notify_one();
    }
}

/// 等待后台写入线程结束，最多等到 `deadline`；返回是否已结束。
fn wait_finished(done: &(Mutex<bool>, Condvar), deadline: Instant) -> bool {
    let Ok(mut guard) = done.0.lock() else {
        return false;
    };
    loop {
        if *guard {
            return true;
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return false;
        };
        if remaining.is_zero() {
            return false;
        }
        guard = match done.1.wait_timeout(guard, remaining) {
            Ok((next, _)) => next,
            Err(_) => return false,
        };
    }
}

/// 当前持有的日志槽位；释放时排空并停止后台线程。
pub struct LogGuard {
    sink: Option<Arc<Sink>>,
    worker: Option<JoinHandle<()>>,
    done: Option<Arc<(Mutex<bool>, Condvar)>>,
}

impl LogGuard {
    /// 未启用或降级时的空句柄。
    pub fn disabled() -> Self {
        Self {
            sink: None,
            worker: None,
            done: None,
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
        // 退出排空有硬上限：只等待到 DRAIN_LIMIT，慢磁盘或阻塞写入不能拖住进程退出。
        let finished = self
            .done
            .as_ref()
            .is_some_and(|done| wait_finished(done, Instant::now() + DRAIN_LIMIT));
        if let Some(worker) = self.worker.take()
            && finished
        {
            // 已确认退出，回收线程句柄；未在时限内退出则分离线程，不阻塞退出。
            let _ = worker.join();
        }
    }
}

/// 接收 tracing 事件：筛选、提取允许字段、格式化并入队。
struct LogLayer {
    sink: Arc<Sink>,
    format: Format,
    filter: Filter,
}

impl LogLayer {
    fn push(&self, event: &CapturedEvent) {
        let urgent = event.level <= Level::WARN;
        self.sink.push(format_record(self.format, event), urgent);
    }
}

fn format_record(format: Format, event: &CapturedEvent) -> String {
    let timestamp = utc_timestamp();
    match format {
        Format::Text => format_text(event, &timestamp),
        Format::Json => format_json(event, &timestamp),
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
        let captured = lineto_log::capture_event(event);
        self.push(&captured);
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(self.filter.max_level())
    }
}

/// 初始化日志：安装全局收集器并启动后台写入线程。
/// 目录不可用、槽位已满或初始化失败时只降级日志，应用照常启动。
pub fn init(format: Format) -> LogGuard {
    let filter = std::env::var("LINETO_LOG")
        .map(|spec| Filter::parse(&spec))
        .unwrap_or_else(|_| Filter::default_info());
    if filter.max_level() == LevelFilter::OFF {
        return LogGuard::disabled();
    }
    let Some(config) = Config::from_env(format, filter) else {
        report_unavailable("找不到可用的日志目录");
        return LogGuard::disabled();
    };
    let filter = config.filter.clone();
    match start_writer(&config) {
        Ok((sink, worker, done)) => {
            let layer = LogLayer {
                sink: Arc::clone(&sink),
                format,
                filter,
            };
            let subscriber = tracing_subscriber::registry::Registry::default().with(layer);
            let guard = LogGuard {
                sink: Some(sink),
                worker: Some(worker),
                done: Some(done),
            };
            if tracing::subscriber::set_global_default(subscriber).is_err() {
                report_unavailable("无法安装日志收集器");
                return LogGuard::disabled();
            }
            install_panic_hook(&guard, format, &config.filter);
            guard
        }
        Err(reason) => {
            report_unavailable(reason);
            LogGuard::disabled()
        }
    }
}

fn install_panic_hook(guard: &LogGuard, format: Format, filter: &Filter) {
    let Some(sink) = guard
        .sink
        .as_ref()
        .filter(|_| filter.allows("app", Level::ERROR))
    else {
        return;
    };
    let sink = Arc::downgrade(sink);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(sink) = sink.upgrade() {
            record_panic(&sink, format);
        }
        previous(info);
    }));
}

fn record_panic(sink: &Sink, format: Format) -> bool {
    // panic 可能正发生在持有队列锁的线程。只试一次，避免异常退出时自锁。
    if let Ok(mut queue) = sink.queue.try_lock() {
        let event = CapturedEvent {
            seq: lineto_log::next_seq(),
            level: Level::ERROR,
            target: "app".to_owned(),
            fields: vec![("event".to_owned(), FieldValue::Str("app.panic".to_owned()))],
        };
        sink.enqueue(&mut queue, format_record(format, &event), true);
        return true;
    }
    false
}

fn report_unavailable(reason: &str) {
    let _ = writeln!(std::io::stderr(), "[lineto-log] {reason}，应用继续运行");
}

use tracing_subscriber::layer::SubscriberExt;

/// 取得一个空闲槽位并启动后台写入线程。
type WriterHandle = (Arc<Sink>, JoinHandle<()>, Arc<(Mutex<bool>, Condvar)>);

fn start_writer(config: &Config) -> Result<WriterHandle, &'static str> {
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
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_done = Arc::clone(&done);
    let worker = std::thread::Builder::new()
        .name("lineto-log".into())
        .spawn(move || {
            run_writer(writer_config, lock, worker_sink);
            if let Ok(mut flag) = worker_done.0.lock() {
                *flag = true;
                worker_done.1.notify_all();
            }
        })
        .map_err(|_| "无法启动日志写入线程")?;
    Ok((sink, worker, done))
}

fn slot_lock_path(dir: &Path, slot: u32) -> PathBuf {
    dir.join(format!("lineto-{slot}.lock"))
}

/// 槽位日志路径。文本与 JSON 使用不同扩展名，切换格式时不会把两种行混写进同一文件。
fn slot_log_path(dir: &Path, slot: u32, format: Format, index: usize) -> PathBuf {
    let extension = match format {
        Format::Text => "log",
        Format::Json => "jsonl",
    };
    if index == 0 {
        dir.join(format!("lineto-{slot}.{extension}"))
    } else {
        dir.join(format!("lineto-{slot}.{index}.{extension}"))
    }
}

/// 依次尝试槽位锁，拿到第一个空闲槽位；锁文件句柄随写入线程存活。
fn acquire_slot(dir: &Path, slots: u32) -> Result<(u32, File), &'static str> {
    std::fs::create_dir_all(dir).map_err(|_| "无法创建日志目录")?;
    let mut opened_slot = false;
    for slot in 0..slots {
        let Ok(lock) = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(slot_lock_path(dir, slot))
        else {
            continue;
        };
        opened_slot = true;
        if lock.try_lock().is_ok() {
            return Ok((slot, lock));
        }
    }
    if opened_slot {
        Err("没有可用的日志槽位")
    } else {
        Err("无法打开日志槽位的锁文件")
    }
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

/// 删除某个槽位超过保留期的旧档（文本 `.log` 与 JSON `.jsonl` 两族都清理）。
fn cleanup_expired(dir: &Path, slot: u32, retention: Duration, now: SystemTime) {
    for format in [Format::Text, Format::Json] {
        for index in 0..MAX_FILES {
            let path = slot_log_path(dir, slot, format, index);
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
///
/// 等待队列时最多等到下一个重试时刻或排空截止时刻，因此没有新事件入队也会按时重试，
/// 退出时也不会无限等待。
fn run_writer(config: WriterConfig, _lock: File, sink: Arc<Sink>) {
    let mut state = WriterState::new(config);
    let mut pending: Option<LogLine> = None;
    let mut retry_at: Option<Instant> = None;
    let mut drain_deadline: Option<Instant> = None;
    let mut hint_shown = false;

    loop {
        let now = Instant::now();
        // 下一次必须醒来的时刻：重试时刻、排空截止时刻或轮询兜底。
        let mut wake = now + Duration::from_millis(100);
        if let Some(at) = retry_at
            && at < wake
        {
            wake = at;
        }
        if let Some(deadline) = drain_deadline
            && deadline < wake
        {
            wake = deadline;
        }
        let timeout = wake.saturating_duration_since(now);
        let shutdown = {
            let Ok(mut queue) = sink.queue.lock() else {
                return;
            };
            if let Some(at) = retry_at.filter(|at| now < *at) {
                let shutting_down = queue.shutdown;
                let Ok((guard, _)) = sink.ready.wait_timeout_while(
                    queue,
                    timeout.min(at.saturating_duration_since(now)),
                    |queue| queue.shutdown == shutting_down,
                ) else {
                    return;
                };
                queue = guard;
            } else if pending.is_none()
                && queue.lines.is_empty()
                && !queue.shutdown
                && sink.dropped.load(Ordering::Relaxed) == 0
            {
                let Ok((guard, _)) = sink.ready.wait_timeout(queue, timeout) else {
                    return;
                };
                queue = guard;
            }
            if pending.is_none() {
                pending = queue.lines.pop_front();
            }
            queue.shutdown
        };
        if shutdown && drain_deadline.is_none() {
            drain_deadline = Some(Instant::now() + DRAIN_LIMIT);
        }

        if drain_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return;
        }
        if retry_at.is_some_and(|at| Instant::now() < at) {
            continue;
        }
        let had_pending = pending.is_some();
        let written = pending
            .as_ref()
            .map_or(Ok(()), |line| state.write(&line.text));
        let result = written.and_then(|()| {
            pending = None;
            state.report_dropped(&sink)
        });
        if result.is_err() {
            if !hint_shown {
                hint_shown = true;
                report_unavailable("日志写入失败，稍后重试");
            }
            retry_at = Some(Instant::now() + RETRY_INTERVAL);
        } else if shutdown && !had_pending {
            return;
        } else {
            retry_at = None;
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
        let path = slot_log_path(&self.config.dir, self.config.slot, self.config.format, 0);
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|_| ())?;
        let end = file.metadata().map_err(|_| ())?.len();
        self.size = complete_line_end(&mut file, end).map_err(|_| ())?;
        if self.size != end {
            file.set_len(self.size).map_err(|_| ())?;
        }
        file.seek(SeekFrom::Start(self.size)).map_err(|_| ())?;
        self.file = Some(file);
        Ok(())
    }

    fn write(&mut self, line: &str) -> Result<(), ()> {
        self.open()?;
        let bytes = line.len() as u64 + 1;
        if self.size > 0 && self.size + bytes > self.config.max_bytes {
            // 轮转失败时返回错误交给上层限速重试，不继续往已满的当前文件追加。
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Err(());
        };
        let mut payload = String::with_capacity(line.len() + 1);
        payload.push_str(line);
        payload.push('\n');
        match file.write_all(payload.as_bytes()) {
            Ok(()) => {
                self.size += payload.len() as u64;
                Ok(())
            }
            Err(_) => {
                // 下次打开先清理半行，再从完整记录的末尾继续。
                self.file = None;
                Err(())
            }
        }
    }

    fn report_dropped(&mut self, sink: &Sink) -> Result<(), ()> {
        let count = sink.dropped.load(Ordering::Relaxed);
        if count > 0 {
            let report = CapturedEvent {
                seq: lineto_log::next_seq(),
                level: Level::WARN,
                target: "app".to_owned(),
                fields: vec![
                    (
                        "event".to_owned(),
                        FieldValue::Str("log.dropped".to_owned()),
                    ),
                    ("count".to_owned(), FieldValue::U64(count)),
                ],
            };
            self.write(&format_record(self.config.format, &report))?;
            sink.dropped.fetch_sub(count, Ordering::Relaxed);
        }
        Ok(())
    }

    fn rotate(&mut self) -> Result<(), ()> {
        // Windows 下必须先关闭当前句柄再改名。
        self.file = None;
        let dir = self.config.dir.clone();
        let slot = self.config.slot;
        let format = self.config.format;
        let keep = self.config.max_files.max(1);
        // 最旧的档位在改名时被覆盖，只保留当前文件和 `keep - 1` 份旧档。
        for index in (1..keep.saturating_sub(1)).rev() {
            let from = slot_log_path(&dir, slot, format, index);
            let to = slot_log_path(&dir, slot, format, index + 1);
            if from.exists() {
                replace_file(&from, &to)?;
            }
        }
        if keep > 1 {
            let current = slot_log_path(&dir, slot, format, 0);
            let first = slot_log_path(&dir, slot, format, 1);
            replace_file(&current, &first)?;
        } else {
            let current = slot_log_path(&dir, slot, format, 0);
            match std::fs::remove_file(&current) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(()),
            }
        }
        self.size = 0;
        self.open()?;
        cleanup_expired(&dir, slot, self.config.retention, SystemTime::now());
        Ok(())
    }
}

/// 返回最后一个完整记录的末尾，跳过异常退出或短写留下的残行。
fn complete_line_end(file: &mut (impl Read + Seek), mut end: u64) -> std::io::Result<u64> {
    let mut bytes = [0; 4096];
    while end > 0 {
        let start = end.saturating_sub(bytes.len() as u64);
        let chunk = &mut bytes[..(end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(chunk)?;
        if let Some(index) = chunk.iter().rposition(|byte| *byte == b'\n') {
            return Ok(start + index as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

/// 把 `from` 改名为 `to`，已存在的目标先移除（Windows 的 rename 不覆盖已有文件）。
fn replace_file(from: &Path, to: &Path) -> Result<(), ()> {
    match std::fs::remove_file(to) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(()),
    }
    std::fs::rename(from, to).map_err(|_| ())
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
        assert!(Filter::parse("ui=debug,info").allows("ui", Level::DEBUG));
        assert!(Filter::parse("info,ui=debug").allows("ui", Level::DEBUG));
        assert!(!Filter::parse("ui=debug,info").allows("engine", Level::DEBUG));
        assert_eq!(Format::parse(" JSON ").as_str(), "json");
        assert_eq!(Format::parse("unknown").as_str(), "text");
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
            .map(|index| slot_log_path(&dir, 0, Format::Text, index))
            .filter(|path| path.exists())
            .collect();
        assert_eq!(files.len(), 3, "只保留当前文件和两份旧档：{files:?}");
        for path in &files {
            let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            assert!(len <= 300, "{} 超过上限：{len}", path.display());
        }
        let current =
            std::fs::read_to_string(slot_log_path(&dir, 0, Format::Text, 0)).expect("当前文件");
        assert!(current.contains("0039"), "当前文件应保留最新记录");
        let oldest =
            std::fs::read_to_string(slot_log_path(&dir, 0, Format::Text, 2)).expect("最旧旧档");
        assert!(!oldest.contains("0039"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_old_files_are_removed_and_fresh_ones_kept() {
        let dir = temp_dir("expire");
        std::fs::write(slot_log_path(&dir, 1, Format::Text, 0), "old").expect("写入");
        std::fs::write(slot_log_path(&dir, 1, Format::Text, 1), "old").expect("写入");
        cleanup_expired(
            &dir,
            1,
            Duration::ZERO,
            SystemTime::now() + Duration::from_secs(1),
        );
        assert!(!slot_log_path(&dir, 1, Format::Text, 0).exists());
        assert!(!slot_log_path(&dir, 1, Format::Text, 1).exists());

        std::fs::write(slot_log_path(&dir, 2, Format::Text, 0), "fresh").expect("写入");
        cleanup_expired(&dir, 2, Duration::from_secs(3600), SystemTime::now());
        assert!(slot_log_path(&dir, 2, Format::Text, 0).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_failure_is_retried_and_does_not_stop_logging() {
        let dir = temp_dir("retry");
        let blocked = dir.join("blocked");
        // 用目录占住日志文件路径，首次打开必然失败。
        let occupied = slot_log_path(&blocked, 0, Format::Text, 0);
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
        let text =
            std::fs::read_to_string(slot_log_path(&blocked, 0, Format::Text, 0)).expect("读取日志");
        assert!(text.contains("second"));
        assert!(!text.contains("first"), "失败的首条记录不应留下半行");

        let json = slot_log_path(&blocked, 0, Format::Json, 0);
        let complete = r#"{"event":"complete"}"#;
        let retried = r#"{"event":"retried"}"#;
        let tail = format!("{complete}\n{{\"event\":\"{}", "x".repeat(4096));
        std::fs::write(&json, tail).expect("模拟写入半行后中断");
        let mut state = WriterState::new(WriterConfig {
            dir: blocked,
            slot: 0,
            format: Format::Json,
            max_bytes: 1024,
            max_files: 3,
            retention: Duration::from_secs(3600),
        });
        state.write(retried).expect("修复残行后写入成功");
        drop(state);
        assert_eq!(
            std::fs::read_to_string(json).expect("读取 JSON 日志"),
            format!("{complete}\n{retried}\n")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slots_are_exclusive_and_extra_instances_degrade() {
        let dir = temp_dir("slots");
        let blocked = slot_lock_path(&dir, 0);
        std::fs::create_dir(&blocked).expect("占住首个锁文件");
        let (slot, lock) = acquire_slot(&dir, 4).expect("后续槽位可用");
        assert_eq!(slot, 1);
        drop(lock);
        std::fs::remove_dir(&blocked).expect("恢复首个槽位");
        let mut held = Vec::new();
        for slot in 0..4 {
            let (got, lock) = acquire_slot(&dir, 4).expect("槽位");
            assert_eq!(got, slot, "按顺序取得空闲槽位");
            held.push(lock);
        }
        assert!(acquire_slot(&dir, 4).is_err(), "超过实例上限应降级");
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
        sink.push("warn-1".into(), true);
        sink.push("warn-2".into(), true);
        sink.push("warn-3".into(), true);
        sink.push("warn-4".into(), true);
        assert_eq!(sink.dropped.load(Ordering::Relaxed), 4);
        let queue = sink.queue.lock().expect("队列");
        let lines: Vec<_> = queue.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(lines, ["warn-1", "warn-2", "warn-3"]);
    }

    #[test]
    fn writer_flushes_and_drains_on_shutdown() {
        let dir = temp_dir("drain");
        let mut cfg = config(dir.clone(), 4096);
        cfg.format = Format::Json;
        let (sink, worker, done) = start_writer(&cfg).expect("启动写入线程");
        let layer = LogLayer {
            sink: Arc::clone(&sink),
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
            layer.push(&event);
        }
        {
            let _queue = sink.queue.lock().expect("队列");
            assert!(!record_panic(&sink, cfg.format));
        }
        // 工作者也会短暂持锁，测试主动重试，直到走到记录成功的分支。
        let deadline = Instant::now() + Duration::from_secs(1);
        while !record_panic(&sink, cfg.format) {
            assert!(Instant::now() < deadline, "应能取得队列锁");
            std::thread::yield_now();
        }
        {
            let mut queue = sink.queue.lock().expect("队列");
            queue.shutdown = true;
            sink.ready.notify_all();
        }
        assert!(
            wait_finished(&done, Instant::now() + Duration::from_secs(2)),
            "线程应在排空后退出"
        );
        worker.join().expect("线程退出");
        let text =
            std::fs::read_to_string(slot_log_path(&dir, 0, Format::Json, 0)).expect("日志文件");
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 6, "退出前应排空全部记录: {text}");
        assert!(
            lines[..5]
                .iter()
                .all(|line| line.starts_with('{') && line.contains("\"event\":\"test.event\""))
        );
        assert!(lines[5].contains("\"event\":\"app.panic\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_count_is_reported_after_successful_write() {
        let dir = temp_dir("dropped");
        let path = slot_log_path(&dir, 0, Format::Text, 0);
        std::fs::create_dir(&path).expect("阻止写盘");
        let sink = Sink::new(1, 1);
        let mut state = WriterState::new(WriterConfig {
            dir: dir.clone(),
            slot: 0,
            format: Format::Text,
            max_bytes: 1024,
            max_files: 3,
            retention: Duration::from_secs(3600),
        });
        sink.push("normal".into(), false);
        sink.push("dropped".into(), false);
        assert!(state.report_dropped(&sink).is_err());
        assert_eq!(sink.dropped.load(Ordering::Relaxed), 1);
        sink.push("real warning".into(), true);
        assert_eq!(sink.queue.lock().expect("队列").lines.len(), 2);
        std::fs::remove_dir(&path).expect("恢复写盘");
        state.report_dropped(&sink).expect("补报丢弃数");
        state.report_dropped(&sink).expect("无需重复补报");
        assert_eq!(sink.dropped.load(Ordering::Relaxed), 0);
        drop(state);
        let text = std::fs::read_to_string(path).expect("读取日志");
        assert_eq!(text.lines().count(), 1);
        assert!(text.contains("WARN app log.dropped") && text.contains("count=1"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn failed_write_retries_without_new_events_until_deadline() {
        let dir = temp_dir("retry-no-event");
        let blocked = dir.join("blocked");
        let occupied = slot_log_path(&blocked, 0, Format::Text, 0);
        std::fs::create_dir_all(&occupied).expect("占位目录");
        let cfg = Config {
            dir: blocked.clone(),
            format: Format::Text,
            filter: Filter::parse("info"),
            max_bytes: 1024,
            max_files: 3,
            retention: Duration::from_secs(3600),
            slots: 4,
            capacity: 16,
            reserve: 4,
        };
        let (sink, worker, done) = start_writer(&cfg).expect("启动写入线程");
        let layer = LogLayer {
            sink: Arc::clone(&sink),
            format: Format::Text,
            filter: Filter::parse("info"),
        };
        layer.push(&CapturedEvent {
            seq: 1,
            level: Level::INFO,
            target: "ui".into(),
            fields: vec![("event".into(), FieldValue::Str("retry.test".into()))],
        });
        // 等第一次写入失败发生，再移走占位目录；之后不再有任何新事件入队。
        let end = Instant::now() + Duration::from_secs(2);
        while occupied.exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(occupied.is_dir(), "占位目录应仍在，首次写入已失败");
        std::fs::remove_dir(&occupied).expect("移除占位");
        // 没有新事件，写入线程也应在重试间隔后自己重试并落盘。
        let end = Instant::now() + Duration::from_secs(3);
        let path = slot_log_path(&blocked, 0, Format::Text, 0);
        while Instant::now() < end {
            if std::fs::read_to_string(&path).is_ok_and(|text| text.contains("retry.test")) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            text.contains("retry.test"),
            "无新事件时也应按时重试：{text:?}"
        );
        {
            let mut queue = sink.queue.lock().expect("队列");
            queue.shutdown = true;
            sink.ready.notify_all();
        }
        assert!(wait_finished(
            &done,
            Instant::now() + Duration::from_secs(2)
        ));
        worker.join().expect("线程退出");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_format_uses_separate_file_and_does_not_mix_with_text() {
        let dir = temp_dir("formats");
        let text_cfg = config(dir.clone(), 4096);
        let (text_sink, text_worker, text_done) = start_writer(&text_cfg).expect("文本写入");
        let text_layer = LogLayer {
            sink: Arc::clone(&text_sink),
            format: Format::Text,
            filter: Filter::parse("info"),
        };
        text_layer.push(&CapturedEvent {
            seq: 1,
            level: Level::INFO,
            target: "ui".into(),
            fields: vec![("event".into(), FieldValue::Str("text.event".into()))],
        });
        {
            let mut queue = text_sink.queue.lock().expect("队列");
            queue.shutdown = true;
            text_sink.ready.notify_all();
        }
        assert!(wait_finished(
            &text_done,
            Instant::now() + Duration::from_secs(2)
        ));
        text_worker.join().expect("文本线程退出");

        let mut json_cfg = config(dir.clone(), 4096);
        json_cfg.format = Format::Json;
        let (json_sink, json_worker, json_done) = start_writer(&json_cfg).expect("JSON 写入");
        let json_layer = LogLayer {
            sink: Arc::clone(&json_sink),
            format: Format::Json,
            filter: Filter::parse("info"),
        };
        json_layer.push(&CapturedEvent {
            seq: 2,
            level: Level::INFO,
            target: "ui".into(),
            fields: vec![("event".into(), FieldValue::Str("json.event".into()))],
        });
        {
            let mut queue = json_sink.queue.lock().expect("队列");
            queue.shutdown = true;
            json_sink.ready.notify_all();
        }
        assert!(wait_finished(
            &json_done,
            Instant::now() + Duration::from_secs(2)
        ));
        json_worker.join().expect("JSON 线程退出");

        let text = std::fs::read_to_string(slot_log_path(&dir, 0, Format::Text, 0)).expect("文本");
        let json = std::fs::read_to_string(slot_log_path(&dir, 0, Format::Json, 0)).expect("JSON");
        assert!(
            text.contains("text.event") && !text.contains("json.event"),
            "{text}"
        );
        assert!(
            json.starts_with('{') && json.contains("json.event") && !json.contains("text.event"),
            "{json}"
        );
        assert_eq!(text.lines().count(), 1, "文本文件只含文本行");
        assert_eq!(json.lines().count(), 1, "JSON 文件只含 JSON 行");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_failure_returns_error_and_does_not_grow_current_file() {
        let dir = temp_dir("rotate-fail");
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(&blocked).expect("目录");
        let current = slot_log_path(&blocked, 0, Format::Text, 0);
        // 先写满当前文件；第一份旧档存在，而第二份旧档位置被非空目录占住，轮转改名必然失败。
        std::fs::write(
            &current,
            format!("{}\n", line("seed padding-padding-padding")),
        )
        .expect("写入完整记录");
        std::fs::write(slot_log_path(&blocked, 0, Format::Text, 1), "old").expect("写入");
        let occupied = slot_log_path(&blocked, 0, Format::Text, 2);
        std::fs::create_dir_all(&occupied).expect("占位");
        std::fs::write(occupied.join("keep.txt"), "keep").expect("占位内容");
        let before = std::fs::metadata(&current).map(|m| m.len()).unwrap_or(0);
        let mut state = WriterState::new(WriterConfig {
            dir: blocked.clone(),
            slot: 0,
            format: Format::Text,
            max_bytes: before,
            max_files: 3,
            retention: Duration::from_secs(3600),
        });
        assert!(
            state.write(&line("overflow")).is_err(),
            "轮转失败应返回错误"
        );
        let after = std::fs::metadata(&current).map(|m| m.len()).unwrap_or(0);
        assert_eq!(before, after, "轮转失败不得继续增长当前文件");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exit_drain_has_bounded_wait_when_writer_is_stuck() {
        let done = (Mutex::new(false), Condvar::new());
        let start = Instant::now();
        assert!(!wait_finished(&done, start + Duration::from_millis(50)));
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Duration::from_millis(40),
            "应等待到截止：{elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(400),
            "等待必须有界：{elapsed:?}"
        );
        *done.0.lock().expect("锁") = true;
        assert!(wait_finished(
            &done,
            Instant::now() + Duration::from_millis(50)
        ));
    }
}
