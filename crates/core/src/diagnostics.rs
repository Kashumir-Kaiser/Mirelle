//! Strictly typed and bounded. No method takes a string, user path or raw error.
use crate::{Action, Code};
use std::collections::VecDeque;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Ready,
    Intake,
    Inspect,
    Confirm,
    Worker,
    Validate,
    Compare,
    Cancel,
    Publish,
    Cleanup,
    Shell,
}
impl Stage {
    fn key(self) -> &'static str {
        match self {
            Self::Ready => "shell.ready",
            Self::Intake => "intake.end",
            Self::Inspect => "inspect.end",
            Self::Confirm => "plan.confirm",
            Self::Worker => "worker.end",
            Self::Validate => "validate.end",
            Self::Compare => "compare.end",
            Self::Cancel => "cancel.end",
            Self::Publish => "publish.end",
            Self::Cleanup => "cleanup.end",
            Self::Shell => "shell.fault",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    None,
    Merge,
    Split,
    Extract,
    PdfCompress,
    Image,
}
impl From<&Action> for Operation {
    fn from(a: &Action) -> Self {
        match a {
            Action::Merge => Self::Merge,
            Action::Split(_) => Self::Split,
            Action::Extract(_) => Self::Extract,
            Action::Compress { .. } => Self::PdfCompress,
            Action::Images { .. } => Self::Image,
        }
    }
}
impl Operation {
    fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Merge => "merge",
            Self::Split => "split",
            Self::Extract => "extract",
            Self::PdfCompress => "pdf_compress",
            Self::Image => "image",
        }
    }
}

/// Immutable export text, constructible only from a typed log.
pub struct Snapshot(String);
impl Snapshot {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Default)]
pub struct Log {
    codes: VecDeque<(Code, u32)>,
    details: VecDeque<String>,
    enabled: bool,
    seq: u64,
    dropped: u64,
    detail_dropped: u64,
    last_warning: Option<(u64, Stage, Operation, Code)>,
    bytes: usize,
}

impl Log {
    pub fn detailed(&self) -> bool {
        self.enabled
    }

    pub fn set_detail(&mut self, enabled: bool) {
        self.details.clear();
        self.last_warning = None;
        self.detail_dropped = 0;
        self.bytes = 0;
        self.seq = 0;
        self.enabled = enabled;
    }
    pub fn clear(&mut self) {
        self.codes.clear();
        self.dropped = 0;
        self.set_detail(self.enabled);
    }

    pub fn record(
        &mut self,
        attempt: u64,
        stage: Stage,
        op: Operation,
        code: Option<Code>,
        elapsed_ms: Option<u64>,
    ) {
        if let Some(c) = code.filter(|c| !matches!(c, Code::Cancelled | Code::NoSavings)) {
            if let Some((prev, count)) = self.codes.back_mut()
                && *prev == c
            {
                *count = count.saturating_add(1);
            } else {
                if self.codes.len() == 32 {
                    self.codes.pop_front();
                    self.dropped = self.dropped.saturating_add(1);
                }
                self.codes.push_back((c, 1));
            }
        }
        if !self.enabled {
            return;
        }
        let warn = code
            .filter(|e| matches!(e, Code::NameTaken | Code::PdfWarning | Code::Cleanup))
            .map(|e| (attempt, stage, op, e));
        if warn.is_some() && warn == self.last_warning {
            return;
        }
        self.last_warning = warn;
        self.seq = self.seq.saturating_add(1);
        let result = match code {
            None => "ok",
            Some(Code::Cancelled) => "cancelled",
            Some(Code::NoSavings) => "skip",
            Some(Code::NameTaken | Code::PdfWarning | Code::Cleanup) => "warn",
            _ => "error",
        };
        let bucket = match elapsed_ms {
            None => "na",
            Some(0..100) => "lt100ms",
            Some(100..1000) => "100ms-1s",
            Some(1000..10000) => "1s-10s",
            _ => "10s-plus",
        };
        let line = format!(
            r#"{{"v":1,"seq":{},"attempt":{attempt},"event":"{}","op":"{}","result":"{result}","code":"{}","elapsed":"{bucket}"}}"#,
            self.seq,
            stage.key(),
            op.key(),
            code.map(Code::label).unwrap_or("OK")
        );
        while self.details.len() >= 256 || self.bytes + line.len() + 1 > 65536 {
            if let Some(old) = self.details.pop_front() {
                self.bytes -= old.len() + 1;
                self.detail_dropped = self.detail_dropped.saturating_add(1);
            } else {
                return;
            }
        }
        self.bytes += line.len() + 1;
        self.details.push_back(line);
    }

    pub fn freeze(&self) -> Snapshot {
        Snapshot(self.snapshot())
    }
    pub fn snapshot(&self) -> String {
        let mut s = format!(
            "{{\"v\":1,\"build\":\"{}\",\"detailed\":{},\"dropped\":{}}}\n",
            env!("CARGO_PKG_VERSION"),
            self.enabled,
            self.dropped.saturating_add(self.detail_dropped)
        );
        for &(code, count) in &self.codes {
            let _ = writeln!(s, r#"{{"code":"{}","count":{count}}}"#, code.label());
        }
        for detail in &self.details {
            s.push_str(detail);
            s.push('\n');
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub topmost: bool,
    pub reduced_motion: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            topmost: true,
            reduced_motion: false,
        }
    }
}
impl Preferences {
    pub fn encode(self) -> [u8; 3] {
        [1, u8::from(self.topmost), u8::from(self.reduced_motion)]
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [1, t @ 0..=1, m @ 0..=1] => Some(Self {
                topmost: *t == 1,
                reduced_motion: *m == 1,
            }),
            _ => None,
        }
    }
}
