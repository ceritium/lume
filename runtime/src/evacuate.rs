//! Frees the garbage of long loops: between turns, moves the values that are
//! still alive to new memory and drops everything else the loop allocated.
use crate::{array_copy, debug, hash_copy, max_chunk, poison, room, str_ref, Array, Chunk, Ctx, Hash, Pad, FIRST_CHUNK, MAX_CHUNK, PAD};
use std::collections::HashSet;
use std::ops::Range;

pub(crate) const MIN_QUOTA: usize = 1024 * 1024;
/// Marks the first word of a string that has moved. The rest is its new address.
const MOVED: u64 = 1 << 63;

#[repr(C)]
pub struct Loop {
    chunks: usize,
    _chunks: Pad,
    ptr: usize,
    _ptr: Pad,
    /// Generated code calls `rt_evacuate` once `Ctx::bytes` reaches this.
    limit: usize,
    _limit: Pad,
    /// How many results of a `map` have moved out.
    done: usize,
    /// The free memory where the next values that stay go.
    free: (usize, usize),
    /// Where the loop started. `chunks` and `ptr` are after what is not visited again.
    start: (usize, usize),
    /// Bytes that moved in the last pass over everything, and since then.
    full: usize,
    moved: usize,
    /// The structs and the results of their methods from after this are of the loop.
    id: u64,
    kept: usize,
    _kept: Pad,
}

struct Evacuation<'a> {
    ctx: &'a mut Ctx,
    /// Chunks added since the loop started, by address, and whether they stay.
    from: Vec<(Chunk, bool)>,
    /// The part the loop may have used of the chunk it started in.
    tail: Range<usize>,
    live: usize,
    moved: usize,
    /// If any struct has results.
    found: Option<Found>,
}
#[derive(Default)]
struct Found {
    /// The numbers of the structs that are alive.
    ids: HashSet<u64>,
    /// The functions that it looked into, as many values can share one.
    functions: HashSet<usize>,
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
        self.moved += bytes;
        let to = self.ctx.alloc(bytes);
        std::ptr::copy_nonoverlapping(p as *const u8, to, bytes);
        to as usize
    }
    unsafe fn string(&mut self, s: usize) -> usize {
        if !self.is_new(s) {
            return s;
        }
        let head = s as *mut u64;
        if *head & MOVED != 0 {
            return (*head & !MOVED) as usize;
        }
        let to = self.relocate(s, 8 + *head as usize);
        if to != s {
            *head = to as u64 | MOVED;
        }
        to
    }
    unsafe fn move_to(&mut self, p: usize, kind: &Pointer) -> (usize, bool) {
        match kind {
            Pointer::List(l) => (self.array(p, l), true),
            Pointer::Fn => self.function(p),
            Pointer::Memo => {
                self.found.iter_mut().for_each(|f| _ = f.ids.insert(p as u64));
                (p, false)
            }
            _ => (self.string(p), false),
        }
    }
    /// Moves the results of the structs that are alive, which can have others inside. A struct from
    /// before the loop is always alive.
    unsafe fn results(&mut self, id: u64, count: usize) {
        if self.found.is_none() {
            return;
        }
        let mut left = self.ctx.memo.order.split_off(count.min(self.ctx.memo.order.len()));
        loop {
            let (alive, rest): (Vec<_>, _) = left.into_iter().partition(|k| k.0 < id || self.found.as_ref().unwrap().ids.contains(&k.0));
            left = rest;
            if alive.is_empty() {
                break;
            }
            for key in alive {
                let mut k = self.ctx.memo.kept[&key];
                if self.is_new(k.at as usize) {
                    k.at = self.relocate(k.at as usize, crate::memo::size(k.slots)) as *mut u64;
                }
                Layout::visit(k.at, k.layout, |p, kind| self.move_to(p, kind));
                self.ctx.memo.kept.insert(key, k);
                self.ctx.memo.order.push(key);
            }
        }
        left.iter().for_each(|k| _ = self.ctx.memo.kept.remove(k));
    }
    /// It never changes, so one that is older than the loop has nothing new inside, except for
    /// structs whose results are new. Returns its place, and whether what it keeps has to be visited.
    unsafe fn function(&mut self, p: usize) -> (usize, bool) {
        let visit = if self.is_new(p) {
            *(p as *const u64) & MOVED == 0
        } else {
            self.found.as_mut().is_some_and(|f| f.functions.insert(p))
        };
        (self.string(p), visit)
    }
    /// Arrays older than the loop stay, but what they point to may be new.
    unsafe fn array(&mut self, mut a: usize, list: &List) -> usize {
        if self.is_new(a) {
            a = self.relocate(a, if list.hash { size_of::<Hash>() } else { size_of::<Array>() });
        }
        if list.hash {
            let hash = &mut *(a as *mut Hash);
            if hash.buckets > 0 && self.is_new(hash.index as usize) {
                hash.index = self.relocate(hash.index as usize, hash.buckets * 4) as *mut u32;
            }
        }
        let array = &mut *(a as *mut Array);
        let bytes = array.cap * list.slots * 8;
        // A buffer extended in place can start in old memory and end in new.
        if bytes > 0 && self.is_new(array.data as usize + bytes - 1) {
            array.data = self.relocate(array.data as usize, bytes) as *mut u64;
        }
        if list.pointers {
            self.live += array.len * list.slots * 8;
        }
        a
    }
}

/// Where the pointers of some values are. It has a character per slot: `s` for a
/// string, `[...]` for an array with the layout of its elements, `{...}` for a
/// hash with that of its entries and `.` for anything else. `@n;` is an array or
/// hash defined in the line `n` after the first, which can contain itself. `&`
/// are the variables of a block, whose layout is the next slot. `x` is a function
/// that is a value: a size, as strings have, its code, and the layout of the
/// variables that go after it. `m` is the number of a struct with memo methods.
pub(crate) type LayoutText = *const usize;
struct Layout<'a> {
    main: &'a [u8],
    lines: Vec<&'a [u8]>,
}
struct List<'a> {
    elem: &'a [u8],
    hash: bool,
    slots: usize,
    /// Whether its elements have any.
    pointers: bool,
}
enum Pointer<'a> {
    Str,
    Block,
    Fn,
    Memo,
    List(List<'a>),
}
impl<'a> Layout<'a> {
    unsafe fn new(text: *const usize) -> Self {
        let mut lines = str_ref(text).as_bytes().split(|c| *c == b'\n');
        Layout { main: lines.next().unwrap_or(&[]), lines: lines.collect() }
    }
    fn list(&self, text: &'a [u8]) -> List<'a> {
        let elem = &text[1..text.len() - 1];
        let mut slots = 0;
        self.each(elem, |_, _| {}, &mut slots);
        List { elem, hash: text[0] == b'{', slots, pointers: elem.iter().any(|c| *c != b'.') }
    }
    /// Calls `f` with the position and kind of each pointer, and counts the slots.
    fn each(&self, layout: &'a [u8], mut f: impl FnMut(usize, &'a [u8]), slots: &mut usize) {
        let mut i = 0;
        while i < layout.len() {
            let end = match layout[i] {
                b'[' | b'{' => i + closing(&layout[i..]),
                b'@' => i + layout[i..].iter().position(|c| *c == b';').unwrap(),
                _ => i,
            };
            if layout[i] != b'.' {
                f(*slots, &layout[i..=end]);
            }
            *slots += 1;
            i = end + 1;
        }
    }
    fn pointers(&self, layout: &'a [u8]) -> (Vec<(usize, Pointer<'a>)>, usize) {
        let (mut out, mut slots) = (vec![], 0);
        let one = |at, text: &'a [u8]| {
            let number = |t: &[u8]| t.iter().fold(0, |n, c| n * 10 + (c - b'0') as usize);
            out.push((at, match text[0] {
                b's' => Pointer::Str,
                b'&' => Pointer::Block,
                b'x' => Pointer::Fn,
                b'm' => Pointer::Memo,
                b'@' => Pointer::List(self.list(self.lines[number(&text[1..text.len() - 1])])),
                _ => Pointer::List(self.list(text)),
            }));
        };
        self.each(layout, one, &mut slots);
        (out, slots)
    }
    /// Visits every pointer, also those inside of others. `f` returns the new place of
    /// each one, and whether to visit what a function keeps. What is left is in a list because
    /// values and blocks can be nested deeper than the stack allows.
    unsafe fn visit(roots: *mut u64, text: *const usize, mut f: impl FnMut(usize, &Pointer) -> (usize, bool)) {
        let mut blocks = vec![(roots, text)];
        while let Some((roots, text)) = blocks.pop() {
            Layout::new(text).walk(roots, &mut blocks, &mut f);
        }
    }
    unsafe fn walk(&self, roots: *mut u64, blocks: &mut Vec<(*mut u64, *const usize)>, f: &mut impl FnMut(usize, &Pointer) -> (usize, bool)) {
        let mut left = vec![(roots, 1, self.main)];
        while let Some((data, len, layout)) = left.pop() {
            let (pointers, slots) = self.pointers(layout);
            for i in 0..len {
                for (at, kind) in &pointers {
                    let p = data.add(i * slots + at);
                    if *p == 0 {
                        continue; // what an optional or a variant does not use
                    }
                    if let Pointer::Block = kind {
                        blocks.push((*p as *mut u64, *p.add(1) as *const usize));
                        continue;
                    }
                    let (to, inside) = f(*p as usize, kind);
                    if let Pointer::Memo = kind {
                        continue;
                    }
                    *p = to as u64;
                    match kind {
                        Pointer::List(list) => {
                            let a = &*(to as *const Array);
                            if list.pointers && a.len > 0 {
                                left.push((a.data, a.len, list.elem));
                            }
                        }
                        Pointer::Fn if inside => {
                            let p = to as *mut u64;
                            blocks.push((p.add(3), *p.add(2) as *const usize));
                        }
                        _ => {}
                    }
                }
            }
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
/// Copies the arrays and hashes of a value, and those inside of them.
#[no_mangle]
pub unsafe extern "C" fn rt_copy(ctx: &mut Ctx, value: *mut u64, layout: *const usize) {
    Layout::visit(value, layout, |p, kind| match kind {
        Pointer::List(l) if l.hash => (hash_copy(ctx, &*(p as *const Hash), l.slots as i64) as usize, true),
        Pointer::List(l) => (array_copy(ctx, &*(p as *const Array), l.slots) as usize, true),
        // They never change.
        _ => (p, false),
    });
}
/// Moves a copy of everything that a value has to `arena`.
pub(crate) unsafe fn copy_to(arena: &mut Ctx, value: *mut u64, layout: *const usize) {
    Layout::visit(value, layout, |p, kind| match kind {
        Pointer::List(l) if l.hash => (hash_copy(arena, &*(p as *const Hash), l.slots as i64) as usize, true),
        Pointer::List(l) => (array_copy(arena, &*(p as *const Array), l.slots) as usize, true),
        Pointer::Memo => (p, false),
        _ => {
            let bytes = 8 + *(p as *const u64) as usize;
            let to = arena.alloc(bytes);
            std::ptr::copy_nonoverlapping(p as *const u8, to, bytes);
            (to as usize, true)
        }
    });
}

impl Ctx {
    fn recycle(&mut self, tail: Range<usize>, freed: Vec<(Chunk, bool)>) {
        poison(tail);
        // Two are enough for the next round to work without malloc.
        self.spare.extend(freed.into_iter().map(|(c, _)| c).filter(|c| c.size <= MAX_CHUNK));
        self.spare.sort_unstable_by_key(|c| std::cmp::Reverse(c.size));
        self.spare.truncate(2);
        self.spare.iter().for_each(|c| poison(c.range()));
    }
    /// The quota, or less if there is not enough memory for so much garbage.
    fn fitting(&self) -> usize {
        if self.quota <= 16 * MIN_QUOTA { self.quota } else { self.quota.min(room::left() / 2).max(MIN_QUOTA) }
    }
    fn loop_limit(&self) -> usize {
        if debug() { 0 } else { self.bytes + self.fitting() }
    }
    /// When what comes next starts in a new chunk, which is full before the next pass.
    fn next_chunk_limit(&self) -> usize {
        let next = self.spare.last().map_or(self.next_size, |c| c.size);
        if debug() { 0 } else { self.bytes + self.fitting().max(next) + 1 }
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_loop(ctx: &mut Ctx, out: *mut Loop) {
    let (chunks, ptr) = ctx.mark();
    out.write(Loop { chunks, _chunks: PAD, ptr, _ptr: PAD, limit: ctx.loop_limit(), _limit: PAD, done: 0, free: (0, 0), start: (chunks, ptr), full: 0, moved: 0, id: ctx.ids.mark(), kept: ctx.memo.order.len(), _kept: PAD });
}
/// `roots` holds every value through which the program can still reach memory
/// that the loop allocated. They are updated in place.
///
/// When much of it stays, it is not moved again until there is twice as much. If not,
/// a loop that fills a list would copy all of it each time.
#[no_mangle]
pub unsafe extern "C" fn rt_evacuate(ctx: &mut Ctx, l: &mut Loop, roots: *mut u64, layout: *const usize) {
    let all = l.moved >= l.full * 2;
    if all {
        (l.chunks, l.free, l.moved) = (l.start.0, (0, 0), 0);
        if l.full > 0 {
            l.ptr = l.start.1;
        }
    }
    let mut from: Vec<_> = ctx.chunks.drain(l.chunks..).map(|c| (c, false)).collect();
    from.sort_unstable_by_key(|(c, _)| c.base);
    ctx.bytes -= from.iter().map(|(c, _)| c.size).sum::<usize>();
    let tail = l.ptr..ctx.chunks.last().map_or(0, |c| c.range().end);
    (ctx.ptr, ctx.end) = l.free;
    ctx.next_size = ctx.quota.min(max_chunk());

    let found = (ctx.memo.order.len() > l.kept).then(Found::default);
    let mut e = Evacuation { ctx, from, tail: tail.clone(), live: 0, moved: 0, found };
    Layout::visit(roots, layout, |p, kind| e.move_to(p, kind));
    e.results(l.id, l.kept);
    let Evacuation { ctx, from, live, moved, .. } = e;

    let (stay, freed): (Vec<_>, Vec<_>) = from.into_iter().partition(|(_, stays)| *stays);
    let stay: Vec<Chunk> = stay.into_iter().map(|(c, _)| c).collect();
    ctx.bytes += stay.iter().map(|c| c.size).sum::<usize>();
    l.moved += moved;
    if all {
        l.full = if moved < (if debug() { 256 } else { MIN_QUOTA }) { 0 } else { moved };
    }
    if l.full > 0 {
        l.free = (ctx.ptr, ctx.end);
        l.chunks = ctx.chunks.len();
        ctx.chunks.extend(stay);
        // What comes next starts in a new chunk.
        ctx.end = ctx.chunks.last().map_or(0, |c| c.range().end);
        ctx.ptr = ctx.end;
        l.ptr = ctx.chunks[l.chunks - 1].range().end;
    } else {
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
    }
    ctx.recycle(tail, freed);
    ctx.quota = live.max(if debug() { FIRST_CHUNK } else { MIN_QUOTA });
    l.limit = if l.full > 0 { ctx.next_chunk_limit() } else { ctx.loop_limit() };
    ctx.check_memory();
}
/// The results of a `map` live until it ends, so each one moves only once, out of
/// the memory that every turn fills again.
#[no_mangle]
pub unsafe extern "C" fn rt_harvest(ctx: &mut Ctx, l: &mut Loop, results: &Array, layout: *const usize) {
    let mut from: Vec<_> = ctx.chunks.drain(l.chunks..).map(|c| (c, false)).collect();
    from.sort_unstable_by_key(|(c, _)| c.base);
    ctx.bytes -= from.iter().map(|(c, _)| c.size).sum::<usize>();
    let tail = l.ptr..ctx.chunks.last().map_or(0, |c| c.range().end);
    (ctx.ptr, ctx.end) = l.free;
    ctx.next_size = MIN_QUOTA.min(max_chunk());

    // Not from `main`, which is only a number for a type that contains itself.
    let one = Layout::new(layout);
    let Some((_, Pointer::List(List { slots, .. }))) = one.pointers(one.main).0.pop() else { unreachable!("a map gives a list") };
    // Without a capacity, its elements stay where they are.
    let mut new = Array::of(results.len - l.done, 0, results.data.add(l.done * slots));
    let found = (ctx.memo.order.len() > l.kept).then(Found::default);
    let mut e = Evacuation { ctx, from, tail: tail.clone(), live: 0, moved: 0, found };
    Layout::visit(&mut (&raw mut new as u64), layout, |p, kind| e.move_to(p, kind));
    e.results(l.id, l.kept);
    let Evacuation { ctx, from, .. } = e;

    l.done = results.len;
    l.free = (ctx.ptr, ctx.end);
    let (stay, freed): (Vec<_>, Vec<_>) = from.into_iter().partition(|(_, stays)| *stays);
    ctx.bytes += stay.iter().map(|(c, _)| c.size).sum::<usize>();
    ctx.chunks.extend(stay.into_iter().map(|(c, _)| c));
    ctx.recycle(tail, freed);
    // What comes next starts in a new chunk.
    ctx.end = ctx.chunks.last().map_or(0, |c| c.range().end);
    ctx.ptr = ctx.end;
    ctx.quota = if debug() { FIRST_CHUNK } else { MIN_QUOTA };
    (l.chunks, l.ptr, l.limit) = (ctx.chunks.len(), ctx.ptr, ctx.next_chunk_limit());
    // The next pass only looks at the values that come after these, which stay.
    (l.id, l.kept) = (ctx.ids.mark(), ctx.memo.order.len());
    ctx.check_memory();
}
