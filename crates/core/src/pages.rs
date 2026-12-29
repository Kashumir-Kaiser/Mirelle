use crate::{Code, OUTPUTS, PAGE_COUNT, RANGE_LEN, SPANS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Span {
    pub slot: u16,
    pub first: u32,
    pub last: u32,
}

impl Span {
    pub fn pages(self) -> crate::Result<u32> {
        if self.first == 0 || self.first > self.last || self.last > PAGE_COUNT {
            Err(Code::Range)
        } else {
            Ok(self.last - self.first + 1)
        }
    }

    pub fn range(self) -> String {
        if self.first == self.last {
            self.first.to_string()
        } else {
            format!("{}-{}", self.first, self.last)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Selection {
    pub spans: Vec<Span>,
    pub total: u32,
    pub repeated_page: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Problem {
    pub code: Code,
    /// One-based field in the comma-separated list.
    pub token: usize,
}

fn page(s: &str, max: u32) -> Option<u32> {
    let s = s.trim_matches(' ');
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse::<u32>().ok().filter(|&n| n != 0 && n <= max)
}

/// Preserve the original order. Only a scratch list of intervals is sorted to detect overlaps.
pub fn extract(text: &str, max: u32) -> Result<Selection, Problem> {
    if max == 0 || max > PAGE_COUNT || text.len() > RANGE_LEN {
        return Err(Problem {
            code: Code::Limit,
            token: 1,
        });
    }
    let mut spans = Vec::new();
    let mut total = 0u32;
    for (i, token) in text.split(',').enumerate() {
        let fail = |code| Problem { code, token: i + 1 };
        if i >= SPANS {
            return Err(fail(Code::Limit));
        }
        let (a, b) = token.split_once('-').unwrap_or((token, token));
        let first = page(a, max).ok_or(fail(Code::Range))?;
        let last = page(b, max).ok_or(fail(Code::Range))?;
        let span = Span {
            slot: 0,
            first,
            last,
        };
        if last < first {
            return Err(fail(Code::Range));
        }
        total = crate::guards::append(&mut spans, span, total, first, last, SPANS, PAGE_COUNT)
            .ok_or(fail(Code::PageLimit))?;
    }
    let mut ordered = spans.clone();
    ordered.sort_unstable_by_key(|s| s.first);
    let repeated_page = ordered
        .windows(2)
        .find(|w| w[1].first <= w[0].last)
        .map(|w| w[1].first);
    Ok(Selection {
        spans,
        total,
        repeated_page,
    })
}

pub fn cut(text: &str, pages: u32, existing: &[u32]) -> crate::Result<u32> {
    if existing.len() >= OUTPUTS - 1 || text.len() > RANGE_LEN {
        return Err(Code::Limit);
    }
    page(text, pages.saturating_sub(1))
        .filter(|n| !existing.contains(n))
        .ok_or(Code::Cut)
}

pub fn split(cuts: &[u32], pages: u32) -> crate::Result<Vec<Span>> {
    if cuts.is_empty() || !(2..=PAGE_COUNT).contains(&pages) {
        return Err(Code::Cut);
    }
    if cuts.len() >= OUTPUTS {
        return Err(Code::Limit);
    }
    let mut sorted = cuts.to_vec();
    sorted.sort_unstable();
    let mut first = 1;
    let mut result = Vec::with_capacity(cuts.len() + 1);
    for last in sorted {
        if last < first || last >= pages {
            return Err(Code::Cut);
        }
        result.push(Span {
            slot: 0,
            first,
            last,
        });
        first = last + 1;
    }
    result.push(Span {
        slot: 0,
        first,
        last: pages,
    });
    Ok(result)
}
