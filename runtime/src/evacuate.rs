//! Frees the garbage of long loops: between turns, moves the values that are
//! still alive to new memory and drops everything else the loop allocated.
use crate::{debug, max_chunk, poison, str_ref, Array, Chunk, Ctx, Hash, FIRST_CHUNK, MAX_CHUNK};
use std::ops::Range;

pub(crate) const MIN_QUOTA: usize = 1024 * 1024;
/// Marks the first word of a string that has moved. The rest is its new address.
const MOVED: usize = 1 << 63;

#[repr(C)]
pub struct Loop {
    chunks: usize,
    ptr: usize,
    /// Generated code calls `rt_evacuate` once `Ctx::bytes` reaches this.
    limit: usize,
}

struct Evacuation<'a> {
    ctx: &'a mut Ctx,
    /// Chunks added since the loop started, by address, and whether they stay.
    from: Vec<(Chunk, bool)>,
    /// The part the loop may have used of the chunk it started in.
    tail: Range<usize>,
    live: usize,
    /// The variables of blocks that are left, with their layout. They are not
    /// visited at once because a block can be inside of many others.
    blocks: Vec<(*mut u64, *const usize)>,
}

impl Evacuation<'_> {
    fn chunk(&self, p: usize) -> Option<usize> {
        let i = self.from.partition_point(|(c, _)| c.range().start <= p).checked_sub(1)?;
        self.from[i].0.range().contains(&p).then_some(i)
    }
    fn is_new(&self, p: usize) -> bool {
        self.tail.contains(&p) || self.chunk(p).is_some()
    }
    /// A block that takes up most of its chunk stays there, which saves copying
    /// large buffers and having them in memory twice.
    unsafe fn relocate(&mut self, p: usize, bytes: usize) -> usize {
        if let Some(i) = self.chunk(p) {
            let (chunk, stays) = &mut self.from[i];
            if chunk.range().start == p && bytes * 2 >= chunk.size {
                *stays = true;
                self.live += bytes;
                return p;
            }
        }
        self.live += bytes;
        let to = self.ctx.alloc(bytes);
        std::ptr::copy_nonoverlapping(p as *const u8, to, bytes);
        to as usize
    }
    unsafe fn string(&mut self, s: usize) -> usize {
        if !self.is_new(s) {
            return s;
        }
        let head = s as *mut usize;
        if *head & MOVED != 0 {
            return *head & !MOVED;
        }
        let to = self.relocate(s, 8 + *head);
        if to != s {
            *head = to | MOVED;
        }
        to
    }
    /// Arrays older than the loop stay, but what they point to may be new.
    unsafe fn array(&mut self, mut a: usize, elem: &[u8], hash: bool) -> usize {
        if a == 0 {
            return a; // the array of an optional that is nil
        }
        if self.is_new(a) {
            a = self.relocate(a, if hash { size_of::<Hash>() } else { size_of::<Array>() });
        }
        if hash {
            let hash = &mut *(a as *mut Hash);
            if hash.buckets > 0 && self.is_new(hash.index as usize) {
                hash.index = self.relocate(hash.index as usize, hash.buckets * 4) as *mut u32;
            }
        }
        let array = &mut *(a as *mut Array);
        let slots = width(elem);
        let bytes = array.cap * slots * 8;
        // A buffer extended in place can start in old memory and end in new.
        if bytes > 0 && self.is_new(array.data as usize + bytes - 1) {
            array.data = self.relocate(array.data as usize, bytes) as *mut u64;
        }
        if elem.iter().any(|c| *c != b'.') {
            self.live += array.len * slots * 8;
            for i in 0..array.len {
                self.values(array.data.add(i * slots), elem);
            }
        }
        a
    }
    /// `layout` has a character per slot: `s` for a string, `[...]` for an
    /// array with the layout of its elements, `{...}` for a hash with that of its
    /// entries, `&` for the variables of a block, whose layout is the next slot,
    /// and `.` for anything else.
    unsafe fn values(&mut self, mut p: *mut u64, layout: &[u8]) {
        let mut i = 0;
        while i < layout.len() {
            match layout[i] {
                b's' => *p = self.string(*p as usize) as u64,
                b'&' => self.blocks.push((*p as *mut u64, *p.add(1) as *const usize)),
                open @ (b'[' | b'{') => {
                    let end = i + closing(&layout[i..]);
                    *p = self.array(*p as usize, &layout[i + 1..end], open == b'{') as u64;
                    i = end;
                }
                _ => {}
            }
            p = p.add(1);
            i += 1;
        }
    }
}
/// Position of the bracket that closes the first one.
fn closing(layout: &[u8]) -> usize {
    let mut depth = 0;
    for (i, c) in layout.iter().enumerate() {
        match c {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i;
        }
    }
    unreachable!("unbalanced layout")
}
/// Number of slots that a layout describes.
fn width(layout: &[u8]) -> usize {
    let (mut depth, mut n) = (0, 0);
    for c in layout {
        n += (depth == 0) as usize;
        match c {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            _ => {}
        }
    }
    n
}

impl Ctx {
    fn loop_limit(&self) -> usize {
        if debug() { 0 } else { self.bytes + self.quota }
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_loop(ctx: &mut Ctx, out: *mut Loop) {
    let (chunks, ptr) = ctx.mark();
    out.write(Loop { chunks, ptr, limit: ctx.loop_limit() });
}
/// `roots` holds every value through which the program can still reach memory
/// that the loop allocated. They are updated in place.
#[no_mangle]
pub unsafe extern "C" fn rt_evacuate(ctx: &mut Ctx, l: &mut Loop, roots: *mut u64, layout: *const usize) {
    let mut from: Vec<_> = ctx.chunks.drain(l.chunks..).map(|c| (c, false)).collect();
    from.sort_unstable_by_key(|(c, _)| c.base);
    ctx.bytes -= from.iter().map(|(c, _)| c.size).sum::<usize>();
    let tail = l.ptr..ctx.chunks.last().map_or(0, |c| c.range().end);
    (ctx.ptr, ctx.end) = (0, 0);
    ctx.next_size = ctx.quota.min(max_chunk());

    let mut e = Evacuation { ctx, from, tail: tail.clone(), live: 0, blocks: vec![] };
    e.values(roots, str_ref(layout).as_bytes());
    while let Some((variables, layout)) = e.blocks.pop() {
        e.values(variables, str_ref(layout).as_bytes());
    }
    let Evacuation { ctx, from, live, .. } = e;

    let (stay, freed): (Vec<_>, Vec<_>) = from.into_iter().partition(|(_, stays)| *stays);
    let stay: Vec<Chunk> = stay.into_iter().map(|(c, _)| c).collect();
    ctx.bytes += stay.iter().map(|c| c.size).sum::<usize>();
    poison(tail.clone());
    if ctx.chunks.len() > l.chunks {
        l.ptr = tail.end;
    } else if let Some(last) = stay.last() {
        (ctx.ptr, ctx.end) = (last.range().end, last.range().end);
        l.ptr = tail.end;
    } else {
        (ctx.ptr, ctx.end) = (tail.start, tail.end);
    }
    // The last chunk has to be the one in use.
    ctx.chunks.splice(l.chunks..l.chunks, stay);
    // Two are enough for the next round to work without malloc.
    ctx.spare.extend(freed.into_iter().map(|(c, _)| c).filter(|c| c.size <= MAX_CHUNK));
    ctx.spare.sort_unstable_by_key(|c| std::cmp::Reverse(c.size));
    ctx.spare.truncate(2);
    ctx.spare.iter().for_each(|c| poison(c.range()));
    ctx.quota = live.max(if debug() { FIRST_CHUNK } else { MIN_QUOTA });
    l.limit = ctx.loop_limit();
}
