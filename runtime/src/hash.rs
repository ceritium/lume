//! Hashes that keep the order of insertion.
use crate::{grow, str_ref, Array, Ctx, Pad, PAD};
use std::hash::{BuildHasher, RandomState};
use std::sync::OnceLock;

/// Up to this many entries, comparing all the keys beats an index.
const SMALL: usize = 8;

/// The first fields are those of `Array`: generated code and `rt_evacuate` treat
/// the entries, a key and the slots of its value, as the elements of an array.
#[repr(C)]
pub struct Hash {
    len: usize,
    _len: Pad,
    cap: usize,
    _cap: Pad,
    data: *mut u64,
    _data: Pad,
    /// Positions of entries plus one, with zero for a free bucket.
    pub(crate) index: *mut u32,
    pub(crate) buckets: usize,
}

/// The key is random because the keys may come from the network.
unsafe fn hash_of(key: u64, is_str: i64) -> usize {
    static STATE: OnceLock<RandomState> = OnceLock::new();
    let state = STATE.get_or_init(RandomState::new);
    (if is_str != 0 { state.hash_one(str_ref(key as *const usize)) } else { state.hash_one(key) }) as usize
}
unsafe fn same(a: u64, b: u64, is_str: i64) -> bool {
    a == b || is_str != 0 && str_ref(a as *const usize) == str_ref(b as *const usize)
}

impl Hash {
    unsafe fn entry(&self, i: usize, slots: i64) -> *mut u64 {
        self.data.add(i * slots as usize)
    }
    /// The bucket that has the key, or the free one where it would go.
    unsafe fn bucket(&self, key: u64, is_str: i64, slots: i64) -> *mut u32 {
        let mut b = hash_of(key, is_str) & (self.buckets - 1);
        loop {
            let at = self.index.add(b);
            if *at == 0 || same(*self.entry(*at as usize - 1, slots), key, is_str) {
                return at;
            }
            b = (b + 1) & (self.buckets - 1);
        }
    }
    unsafe fn fill_index(&mut self, is_str: i64, slots: i64) {
        std::ptr::write_bytes(self.index, 0, self.buckets);
        for i in 0..self.len {
            *self.bucket(*self.entry(i, slots), is_str, slots) = i as u32 + 1;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn rt_hash_new(ctx: &mut Ctx, cap: usize, slots: i64) -> *mut Hash {
    new_hash(ctx, cap, slots, false)
}
unsafe fn new_hash(ctx: &mut Ctx, cap: usize, slots: i64, can_fail: bool) -> *mut Hash {
    let hash = ctx.alloc(size_of::<Hash>()) as *mut Hash;
    if can_fail && !ctx.fits(cap * slots as usize * 8) {
        return std::ptr::null_mut();
    }
    let data = ctx.alloc(cap * slots as usize * 8) as *mut u64;
    hash.write(Hash { len: 0, _len: PAD, cap, _cap: PAD, data, _data: PAD, index: std::ptr::null_mut(), buckets: 0 });
    hash
}
/// The entry of a key, or null.
#[no_mangle]
pub unsafe extern "C" fn rt_hash_find(h: &Hash, key: u64, is_str: i64, slots: i64) -> *mut u64 {
    let i = if h.buckets == 0 {
        (0..h.len).find(|i| same(*h.entry(*i, slots), key, is_str))
    } else {
        (*h.bucket(key, is_str, slots) as usize).checked_sub(1)
    };
    i.map_or(std::ptr::null_mut(), |i| h.entry(i, slots))
}
/// The entry of a key, which is added if it is missing. The caller has to store
/// the value.
#[no_mangle]
pub unsafe extern "C" fn rt_hash_entry(ctx: &mut Ctx, h: &mut Hash, key: u64, is_str: i64, slots: i64) -> *mut u64 {
    add(ctx, h, key, is_str, slots, true)
}
/// For the runtime, which cannot stop there.
pub(crate) unsafe fn hash_entry(ctx: &mut Ctx, h: &mut Hash, key: u64, is_str: i64, slots: i64) -> *mut u64 {
    add(ctx, h, key, is_str, slots, false)
}
unsafe fn add(ctx: &mut Ctx, h: &mut Hash, key: u64, is_str: i64, slots: i64, can_fail: bool) -> *mut u64 {
    let found = rt_hash_find(h, key, is_str, slots);
    if !found.is_null() {
        return found;
    }
    if h.len == h.cap && !grow(ctx, &mut *(h as *mut Hash as *mut Array), slots as usize, can_fail) {
        return std::ptr::null_mut();
    }
    let entry = h.entry(h.len, slots);
    *entry = key;
    h.len += 1;
    if h.len > SMALL && h.len * 4 > h.buckets * 3 {
        assert!(h.len < u32::MAX as usize / 4, "hash too large");
        h.buckets = (h.len * 2).next_power_of_two();
        h.index = ctx.alloc(h.buckets * 4) as *mut u32;
        h.fill_index(is_str, slots);
    } else if h.buckets > 0 {
        *h.bucket(key, is_str, slots) = h.len as u32;
    }
    entry
}
#[no_mangle]
pub unsafe extern "C" fn rt_hash_remove(h: &mut Hash, entry: *mut u64, is_str: i64, slots: i64) {
    if entry.is_null() {
        return;
    }
    let after = h.entry(h.len, slots).offset_from(entry) as usize - slots as usize;
    std::ptr::copy(entry.add(slots as usize), entry, after);
    h.len -= 1;
    if h.buckets > 0 {
        h.fill_index(is_str, slots);
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_hash_copy(ctx: &mut Ctx, h: &Hash, slots: i64) -> *mut Hash {
    copy(ctx, h, slots, true)
}
pub(crate) unsafe fn hash_copy(ctx: &mut Ctx, h: &Hash, slots: i64) -> *mut Hash {
    copy(ctx, h, slots, false)
}
unsafe fn copy(ctx: &mut Ctx, h: &Hash, slots: i64, can_fail: bool) -> *mut Hash {
    let copy = new_hash(ctx, h.len, slots, can_fail);
    if copy.is_null() {
        return copy;
    }
    std::ptr::copy_nonoverlapping(h.data, (*copy).data, h.len * slots as usize);
    (*copy).len = h.len;
    if h.buckets > 0 {
        (*copy).index = ctx.alloc(h.buckets * 4) as *mut u32;
        (*copy).buckets = h.buckets;
        std::ptr::copy_nonoverlapping(h.index, (*copy).index, h.buckets);
    }
    copy
}
