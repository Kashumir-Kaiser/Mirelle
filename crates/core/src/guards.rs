//! Checked by Verus as a standalone library. Cargo builds the same bodies
//! without the proof annotations. Compiler, allocator, Vec specification,
//! ticket creation and external I/O are outside these two contracts.
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost,verus_spec(ret =>
    ensures
        ret.is_some() == (old(spans)@.len()<cap && 1<=first<=last<=page_cap && total+last-first+1<=page_cap),
        ret.is_some() ==> ret.unwrap() == total+last-first+1,
        ret.is_some() ==> final(spans)@ == old(spans)@.push(item),
        ret.is_none() ==> final(spans)@ == old(spans)@,
))]
pub fn append<T>(
    spans: &mut Vec<T>,
    item: T,
    total: u32,
    first: u32,
    last: u32,
    cap: usize,
    page_cap: u32,
) -> Option<u32> {
    if spans.len() >= cap || first == 0 || last < first || last > page_cap {
        return None;
    }
    let len = last - first + 1;
    if total > page_cap - len {
        return None;
    }
    spans.push(item);
    Some(total + len)
}

#[cfg_attr(verus_keep_ghost,verus_spec(ret =>
    ensures ret == (current == requested && revision==draft && ready)
))]
pub fn permit_save(current: u64, revision: u64, requested: u64, draft: u64, ready: bool) -> bool {
    current == requested && revision == draft && ready
}
