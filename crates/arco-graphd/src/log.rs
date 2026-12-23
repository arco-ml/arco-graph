//! The service log shared with the other arco-ml products (ISS-028, block L4).
//!
//! When `ARCOML_LOG_DIR` is set, every event becomes one JSON line in
//! `<ARCOML_LOG_DIR>/arco-graph/arco-graph-YYYYMMDD.jsonl` (UTC date), with the common fields:
//! `ts`, `livello`, `prodotto`, `versione`, `componente`, `messaggio`, `codice`, `avvio`,
//! `pid` and, for errors, `eccezione` (`tipo`, `messaggio`, `stack`). Other fields of an event
//! go under `dati`. Without the variable nothing is written and stderr stays as it was.
//!
//! The level is `info` (errors, warnings and the events that matter: starts, stops,
//! refusals) unless `ARCOML_LOG_LEVEL` asks for `errore`, `avviso`, `dettaglio` (every
//! request) or `traccia`. The start id written in every line is `ARCOML_AVVIO` or, without
//! it, `ARCOKEN_START` (the id in Ken's start receipt, not a secret: common rule of 11/12).
//! A logging failure never stops the service. Request parameters and tokens are never logged.
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Map, Value};
use tracing::{
    Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    level_filters::LevelFilter,
    span,
};

pub(crate) const PRODUCT: &str = "arco-graph";

/// Installs the file log when `ARCOML_LOG_DIR` is set; returns whether it did.
pub(crate) fn init() -> bool {
    let Some(root) = std::env::var_os("ARCOML_LOG_DIR").filter(|value| !value.is_empty()) else {
        return false;
    };
    let max = match std::env::var("ARCOML_LOG_LEVEL") {
        Ok(name) => level_named(&name).unwrap_or_else(|| {
            eprintln!("ARCOML_LOG_LEVEL {name:?} is not a level; using info");
            Level::INFO
        }),
        Err(_) => Level::INFO,
    };
    let dir = PathBuf::from(root).join(PRODUCT);
    if let Err(error) = fs::create_dir_all(&dir) {
        eprintln!("log directory unavailable, logging to stderr only: {error}");
        return false;
    }
    let log = FileLog {
        dir,
        max,
        start: ["ARCOML_AVVIO", "ARCOKEN_START"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|id| !id.is_empty())),
        file: Mutex::new(None),
        next_span: AtomicU64::new(1),
    };
    if tracing::subscriber::set_global_default(log).is_err() {
        return false;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let stack = std::backtrace::Backtrace::force_capture().to_string();
        let location = info
            .location()
            .map(|place| format!("{}:{}", place.file(), place.line()))
            .unwrap_or_default();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".to_owned());
        tracing::error!(
            codice = "graph.panico",
            eccezione.tipo = "panic",
            eccezione.messaggio = %message,
            eccezione.stack = %format!("{location}\n{stack}"),
            "il processo si ferma per un errore interno"
        );
        previous(info);
    }));
    true
}

/// The level names of the common log, from the least to the most detailed.
pub(crate) fn level_name(level: &Level) -> &'static str {
    match *level {
        Level::ERROR => "errore",
        Level::WARN => "avviso",
        Level::INFO => "info",
        Level::DEBUG => "dettaglio",
        Level::TRACE => "traccia",
    }
}

fn level_named(name: &str) -> Option<Level> {
    [
        Level::ERROR,
        Level::WARN,
        Level::INFO,
        Level::DEBUG,
        Level::TRACE,
    ]
    .into_iter()
    .find(|level| level_name(level) == name)
}

/// An error and its sources, first line first: the `stack` of a Rust error.
pub(crate) fn error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut lines = vec![error.to_string()];
    let mut source = error.source();
    while let Some(cause) = source {
        lines.push(cause.to_string());
        source = cause.source();
    }
    lines.join("\n")
}

struct FileLog {
    dir: PathBuf,
    max: Level,
    start: Option<String>,
    /// The open file and its UTC day; a new day opens a new file.
    file: Mutex<Option<(String, File)>>,
    next_span: AtomicU64,
}

impl FileLog {
    fn write(&self, day: &str, line: &[u8]) {
        let Ok(mut slot) = self.file.lock() else {
            return;
        };
        if slot.as_ref().is_none_or(|(open, _)| open != day) {
            let path = self.dir.join(format!("{PRODUCT}-{day}.jsonl"));
            match OpenOptions::new().create(true).append(true).open(&path) {
                Ok(file) => *slot = Some((day.to_owned(), file)),
                Err(error) => {
                    eprintln!("cannot open the log file: {error}");
                    *slot = None;
                    return;
                }
            }
        }
        if let Some((_, file)) = slot.as_mut() {
            // One write per line, so lines of several processes do not mix.
            let _ = file.write_all(line);
        }
    }
}

impl Subscriber for FileLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= self.max
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::from_level(self.max))
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed))
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let (day, ts) = utc_now();
        let mut fields = Fields::default();
        event.record(&mut fields);
        let metadata = event.metadata();
        let component = fields.component.take().unwrap_or_else(|| {
            let target = metadata.target();
            target
                .strip_prefix("arco_graphd::")
                .unwrap_or(if target == "arco_graphd" {
                    "main"
                } else {
                    target
                })
                .replace("::", "/")
        });
        let mut line = Map::new();
        line.insert("ts".into(), ts.into());
        line.insert("livello".into(), level_name(metadata.level()).into());
        line.insert("prodotto".into(), PRODUCT.into());
        line.insert("versione".into(), env!("CARGO_PKG_VERSION").into());
        line.insert("componente".into(), component.into());
        line.insert(
            "messaggio".into(),
            fields.message.take().unwrap_or_default().into(),
        );
        if let Some(code) = fields.code.take() {
            line.insert("codice".into(), code.into());
        }
        if let Some(start) = &self.start {
            line.insert("avvio".into(), start.clone().into());
        }
        line.insert("pid".into(), std::process::id().into());
        if !fields.exception.is_empty() {
            line.insert("eccezione".into(), Value::Object(fields.exception));
        }
        if !fields.data.is_empty() {
            line.insert("dati".into(), Value::Object(fields.data));
        }
        let Ok(mut bytes) = serde_json::to_vec(&Value::Object(line)) else {
            return;
        };
        bytes.push(b'\n');
        self.write(&day, &bytes);
    }

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

#[derive(Default)]
struct Fields {
    message: Option<String>,
    code: Option<String>,
    component: Option<String>,
    exception: Map<String, Value>,
    data: Map<String, Value>,
}

impl Fields {
    fn put(&mut self, field: &Field, value: Value) {
        let name = field.name();
        match name {
            "message" => self.message = Some(text(value)),
            "codice" => self.code = Some(text(value)),
            "componente" => self.component = Some(text(value)),
            _ => match name.strip_prefix("eccezione.") {
                Some(part) => {
                    self.exception.insert(part.to_owned(), value);
                }
                None => {
                    self.data.insert(name.to_owned(), value);
                }
            },
        }
    }
}

fn text(value: Value) -> String {
    match value {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.put(field, format!("{value:?}").into());
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.put(field, value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.put(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.put(field, value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.put(field, value.into());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.put(field, value.into());
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.put(field, value.to_string().into());
    }
}

/// The UTC day (`YYYYMMDD`) and the timestamp (`YYYY-MM-DDTHH:MM:SS.mmmZ`) of now.
pub(crate) fn utc_now() -> (String, String) {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format_utc(elapsed.as_secs(), elapsed.subsec_millis())
}

fn format_utc(seconds: u64, millis: u32) -> (String, String) {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    (
        format!("{year:04}{month:02}{day:02}"),
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
            rest / 3600,
            rest % 3600 / 60,
            rest % 60
        ),
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_dates_and_timestamps() {
        assert_eq!(
            format_utc(0, 0),
            ("19700101".into(), "1970-01-01T00:00:00.000Z".into())
        );
        // 2024-02-29 23:59:59.999, a leap day.
        assert_eq!(
            format_utc(1_709_251_199, 999),
            ("20240229".into(), "2024-02-29T23:59:59.999Z".into())
        );
        // 2026-12-11 07:05:03.042.
        assert_eq!(
            format_utc(1_796_972_703, 42),
            ("20261211".into(), "2026-12-11T07:05:03.042Z".into())
        );
    }

    #[test]
    fn level_names_round_trip() {
        for level in [
            Level::ERROR,
            Level::WARN,
            Level::INFO,
            Level::DEBUG,
            Level::TRACE,
        ] {
            assert_eq!(level_named(level_name(&level)), Some(level));
        }
        assert_eq!(level_named("evento"), None);
    }
}
