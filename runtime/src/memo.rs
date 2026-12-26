//! What `memo def` keeps: the result of each method, by the number of the struct. They are in the
//! arena as any other value, and go away with their struct: when a region ends, or when a loop
//! frees its garbage.
use crate::evacuate::{copy_to, LayoutText};
use crate::Ctx;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

type Key = (u64, u64);
#[derive(Clone, Copy)]
pub(crate) struct Kept {
    pub at: *mut u64,
    pub slots: usize,
    pub layout: LayoutText,
}
#[derive(Default)]
pub(crate) struct Memo {
    pub kept: HashMap<Key, Kept>,
    /// From the oldest to the newest.
    pub order: Vec<Key>,
}
/// The numbers of a task. One that it takes is larger than all those that it can see: groups are
/// given in order, and who starts some tasks waits for them.
#[derive(Default)]
pub(crate) struct Ids {
    next: u64,
    end: u64,
}
/// How many a task takes at once.
const MANY: u64 = 1 << 16;
static LAST: AtomicU64 = AtomicU64::new(1);
impl Ids {
    /// Not larger than any of those that come later.
    pub fn mark(&self) -> u64 {
        if self.end == 0 { LAST.load(Ordering::Relaxed) * MANY } else { self.next }
    }
    fn more(&mut self) {
        self.next = LAST.fetch_add(1, Ordering::Relaxed) * MANY;
        self.end = self.next + MANY;
    }
    /// The next ones go after those of a task that ended.
    pub fn adopt(&mut self, other: Ids) {
        if other.end > 0 {
            self.more();
        }
    }
}

/// A number that no other struct has, in any task. It changes when the struct does.
#[no_mangle]
pub extern "C" fn rt_memo_id(ctx: &mut Ctx) -> u64 {
    if ctx.ids.next == ctx.ids.end {
        ctx.ids.more();
    }
    ctx.ids.next += 1;
    ctx.ids.next - 1
}
/// The result of the method `key`, or null.
#[no_mangle]
pub extern "C" fn rt_memo(ctx: &mut Ctx, id: u64, key: u64) -> usize {
    ctx.memo.kept.get(&(id, key)).map_or(0, |k| k.at as usize)
}
/// Keeps a copy of it, and returns where.
#[no_mangle]
pub unsafe extern "C" fn rt_memo_keep(ctx: &mut Ctx, id: u64, key: u64, value: *const u64, slots: usize, layout: LayoutText) -> *mut u64 {
    let k = keep(ctx, Kept { at: value as *mut u64, slots, layout });
    if ctx.memo.kept.insert((id, key), k).is_none() {
        ctx.memo.order.push((id, key));
    }
    k.at
}
/// As much as the entry takes in the table too, so that loops know when to free them.
pub(crate) fn size(slots: usize) -> usize {
    8 * slots + size_of::<(Key, Key, Kept)>()
}
unsafe fn keep(ctx: &mut Ctx, k: Kept) -> Kept {
    let at = ctx.alloc(size(k.slots)) as *mut u64;
    std::ptr::copy_nonoverlapping(k.at, at, k.slots);
    copy_to(ctx, at, k.layout);
    Kept { at, ..k }
}

impl Ctx {
    /// The next line of the console can have other methods.
    pub fn forget(&mut self) {
        self.memo = Memo::default();
    }
    /// Frees a region. No struct made inside is alive, but the results of older ones stay.
    pub(crate) unsafe fn reset_memo(&mut self, mark: (usize, usize), id: u64, count: usize) {
        if self.memo.order.len() <= count {
            return self.reset(mark);
        }
        let mut apart = Ctx::new();
        let mut stay = vec![];
        for key in self.memo.order.split_off(count) {
            let k = self.memo.kept.remove(&key).unwrap();
            if key.0 < id {
                stay.push((key, keep(&mut apart, k)));
            }
        }
        self.reset(mark);
        for (key, k) in stay {
            let k = keep(self, k);
            self.memo.kept.insert(key, k);
            self.memo.order.push(key);
        }
    }
}
