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
            seq: crate::next_seq(),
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
    let text = std::fs::read_to_string(slot_log_path(&dir, 0, Format::Json, 0)).expect("日志文件");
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
