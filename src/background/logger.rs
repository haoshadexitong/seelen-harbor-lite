use std::sync::{
    LazyLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

use owo_colors::OwoColorize;

use crate::{error::Result, platform::paths};

static LOG_ERROR_COUNT: AtomicU64 = AtomicU64::new(0);
static LOG_WARN_COUNT: AtomicU64 = AtomicU64::new(0);
static PROCESS_STARTED_AT: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn log_error_count() -> u64 {
    LOG_ERROR_COUNT.load(Ordering::Relaxed)
}

pub fn log_warn_count() -> u64 {
    LOG_WARN_COUNT.load(Ordering::Relaxed)
}

pub fn process_uptime_secs() -> u64 {
    PROCESS_STARTED_AT.elapsed().as_secs()
}

pub struct SeelenLogger {}

fn format_now() -> String {
    static FMT: LazyLock<Vec<time::format_description::BorrowedFormatItem>> = LazyLock::new(|| {
        time::format_description::parse_borrowed::<1>(
            "[[[year]-[month]-[day]][[[hour]:[minute]:[second]]",
        )
        .expect("valid time format")
    });

    time::OffsetDateTime::now_local()
        .unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        .format(&FMT)
        .unwrap_or_else(|_| "?time?".to_owned())
}

impl SeelenLogger {
    const MAX_LOG_SIZE: u64 = 5 * 1024 * 1024; // 5MB

    pub fn init() -> Result<()> {
        let _ = *PROCESS_STARTED_AT;
        let logs_folder = paths::local_data_dir()?.join("com.harbor.seelen-lite/logs");
        std::fs::create_dir_all(&logs_folder)?;

        let log_path = logs_folder.join("Harbor Lite.log");
        if log_path.exists() {
            let metadata = std::fs::metadata(&log_path)?;
            if metadata.len() > Self::MAX_LOG_SIZE {
                let bak_path = logs_folder.join("Harbor Lite.log.bak");
                std::fs::rename(&log_path, &bak_path)?;
            }
        }

        let file_dispatch = fern::Dispatch::new()
            .format(|out, message, record| {
                match record.level() {
                    log::Level::Error => {
                        LOG_ERROR_COUNT.fetch_add(1, Ordering::Relaxed);
                    }
                    log::Level::Warn => {
                        LOG_WARN_COUNT.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => {}
                }
                out.finish(format_args!(
                    "{}[{}][{}] {}",
                    format_now(),
                    record.level(),
                    record.target(),
                    message
                ))
            })
            .chain(fern::log_file(log_path)?);

        let dispatch = fern::Dispatch::new()
            .level(log::LevelFilter::Trace)
            .level_for("tao", log::LevelFilter::Error)
            .level_for("os_info", log::LevelFilter::Error)
            .level_for("notify", log::LevelFilter::Error)
            .level_for("notify_debouncer_full", log::LevelFilter::Error)
            .level_for("slu_ipc::app", log::LevelFilter::Debug)
            .level_for("wmi", log::LevelFilter::Error)
            .level_for("tungstenite", log::LevelFilter::Error)
            .level_for("tokio_tungstenite", log::LevelFilter::Error)
            .chain(file_dispatch);

        #[cfg(dev)]
        let dispatch = dispatch.chain(
            fern::Dispatch::new()
                .format(|out, message, record| {
                    out.finish(format_args!(
                        "{}[{}][{}] {}",
                        format_now(),
                        match record.level() {
                            log::Level::Error => "ERROR".red().to_string(),
                            log::Level::Warn => "WARN~".yellow().to_string(),
                            log::Level::Info => "INFO~".bright_blue().to_string(),
                            log::Level::Debug => "DEBUG".bright_green().to_string(),
                            log::Level::Trace => "TRACE".bright_black().to_string(),
                        },
                        if record.level() == log::Level::Error {
                            record
                                .file()
                                .filter(|f| !f.contains("exposed.rs"))
                                .map(|f| {
                                    format!(
                                        "{}:{}",
                                        f.replace("\\", "/"),
                                        record.line().unwrap_or_default()
                                    )
                                })
                                .unwrap_or_else(|| record.target().to_owned())
                                .bright_red()
                                .to_string()
                        } else {
                            record.target().bright_black().to_string()
                        },
                        message
                    ))
                })
                .chain(std::io::stdout()),
        );

        dispatch.apply()?;
        register_panic_hook();
        Ok(())
    }
}

pub fn register_panic_hook() {
    let base_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let cause = info
            .payload()
            .downcast_ref::<String>()
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                info.payload()
                    .downcast_ref::<&str>()
                    .unwrap_or(&"<cause unknown>")
                    .to_string()
            });

        let mut string_location = String::from("<location unknown>");
        if let Some(location) = info.location() {
            string_location = format!(
                "{}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            );
        }

        log::error!("A panic occurred:\n  Cause: {cause}\n  Location: {string_location}");
        base_hook(info);
    }));
}
