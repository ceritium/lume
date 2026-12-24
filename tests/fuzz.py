"""Runs random programs normally and in the arena's debug mode, which frees
memory as early as possible: any difference is a use of freed memory. Those that
call functions with blocks also run with copies of the arguments: a difference
there is a value that changed through another name. A program that fails is kept,
and its seed repeats it.

usage: fuzz.py [SECONDS [FIRST_SEED [WORKERS]]]"""
import collections
import os
import pathlib
import random
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

LUME = pathlib.Path(__file__).resolve().parent.parent / 'target/release/lume'
SECONDS, SEED, WORKERS = [int(a) for a in sys.argv[1:]] + [20, 1, 2][len(sys.argv) - 1:]
DIR = pathlib.Path(tempfile.mkdtemp(prefix='lume-fuzz-'))
# Types: string, array, array of arrays, struct, array of structs.
STR,ARR,ROWS,REC,RECS,FN='s','a','r','c','cs','f'
class G:
    def __init__(g,seed,clash):
        g.r=random.Random(seed); g.n=0; g.clash=clash; g.locked=[]; g.budget=60; g.turns=[]
    def id(g,p='v'): g.n+=1; return f'{p}{g.n}'
    # vars: list of (expr, type, writable)
    def pick(g,vs,ty,w=False):
        c=[v for v in vs if v[1]==ty and (v[2] or not w) and not(w and not g.clash and any(v[0].split('.')[0]==l or l=='*' for l in g.locked))]
        return g.r.choice(c)[0] if c else None
    def int(g,vs):
        c=[v[0] for v in vs if v[1]=='i']; return g.r.choice(c) if c and g.r.random()<.8 else str(g.r.randint(0,9))
    def s(g,vs,d=0):
        r=g.r.random(); v=g.pick(vs,STR)
        if v and r<.35: return v
        if v and r<.4: return v+g.r.choice(['[0..3]','.upcase','.replace("1", "22")[0..6]','.split("#").join("-")'])
        a=g.pick(vs,ARR)
        if a and r<.5: return f'at({a}, {g.int(vs)})'
        if v and r<.6: return f'"{g.r.choice("abcxyz")}#{{{v}.size}}-#{{{g.int(vs)}}}"'
        return f'"{g.r.choice("klmnop")}#{{{g.int(vs)}}}"'
    def a(g,vs,d=0):
        r=g.r.random(); a=g.pick(vs,ARR); q=g.pick(vs,ROWS)
        if a and r<.2: return a
        if a and r<.26: return a+g.r.choice(['[0..1]','.sort','.reverse',f'[0..2] + [{g.s(vs)}]','.sort_by(&.size)'])
        if q and r<.35: return f'row({q}, {g.int(vs)})'
        f=g.pick(vs,FN)
        if f and r<.42: return f'{f}.call({g.s(vs)})'
        if d<1 and a and r<.5 and g.budget>0:
            return g.block(vs,a,ARR)
        return '['+', '.join(g.s(vs) for _ in range(g.r.randint(1,3)))+']'
    def block(g,vs,over,want):
        """An iteration whose body also runs statements."""
        x=g.id('x'); lock=over.split('.')[0]; g.locked.append(lock)
        inner=vs+[(x,STR,False)]
        op=g.r.choice(['map','select','reduce'])
        if op=='reduce':
            acc=g.id('acc'); body=g.turn(g.a,inner+[(acc,ARR,False)],1,2); last=f'[{g.s(inner)}, at({acc}, 0)]'
            out=f'{over}.reduce([{g.s(vs)}]) {{ |{acc}, {x}|\n{body}\n{last}\n}}'
        else:
            body=g.turn(g.s if op=='map' else lambda vs:f'{g.int(vs)} > 4',inner,1,2); last=g.s(inner) if op=='map' else f'{x}.size % 2 == 0'
            out=f'{over}.{op} {{ |{x}|\n{body}\n{last}\n}}'
        g.locked.pop(); return out
    def q(g,vs):
        r=g.r.random(); q=g.pick(vs,ROWS)
        if q and r<.2: return q
        if q and r<.3: return q+g.r.choice(['[0..0]','.reverse',f'[0..1] + [{g.a(vs,1)}]','.sort_by(&.size)'])
        return '['+', '.join(g.a(vs,1) for _ in range(g.r.randint(1,2)))+']'
    def c(g,vs):
        c=g.pick(vs,REC)
        if c and g.r.random()<.25: return c
        return f'Rec.new({g.s(vs)}, {g.a(vs,1)}, {g.q(vs)})'
    def idx(g,vs):
        if g.budget>0 and g.r.random()<.12:
            g.locked.append('*'); k=g.id('k'); b=g.turn(g.int,vs+[(k,'i',False)],1,2); g.locked.pop()
            return f'(1..2).sum {{ |{k}|\n{b}\n0\n}}'
        return '0'
    def fn(g,vs):
        """A function with copies of what it uses. It calls another one only at the end, so
        that long chains do not take forever."""
        f=g.pick(vs,FN); x=g.id('x'); d=g.r.random()
        if f and d<.15: return f
        if f and d<.3: return f'after({f}, {g.a(vs,1)})'
        mine=[(v,t,False) for v,t,_ in vs if t not in (FN,'o')]+[(x,STR,False)]
        turns,g.turns=g.turns,[]; b=g.turn(lambda vs:g.a(vs,1),mine,2,3).replace('ig2 = ','puts '); g.turns=turns
        return f'->({x}) {{\n{b}\n{f"{f}.call({x})[0..3] + " if f and d<.6 else ""}{g.a(mine,1)}\n}}'
    def turn(g,value,vs,depth,n):
        """The statements of a loop or a block. `value` makes what `next` gives."""
        g.turns.append(value); out=g.stmts(vs,depth,n); g.turns.pop(); return out
    def stmts(g,vs,depth,n):
        vs=list(vs); out=[]
        for _ in range(g.r.randint(1,n)): out.append(g.stmt(vs,depth))
        return '\n'.join(out)
    def stmt(g,vs,depth):
        g.budget-=1; r=g.r.random(); R=g.r
        if g.turns and R.random()<.07:
            v=g.turns[-1]; c=f'if {g.int(vs)} % 3 == 0'
            if v: return f'next {v(vs)} {c}'
            return f'{R.choice(["next","break"])} {c}'
        if depth<3 and g.budget>0 and r<.3:
            k=g.id('i'); kind=R.choice(['while','each','over','over'])
            if kind=='while':
                return f'{k} = 0\nwhile {k} < {R.randint(2,6)}\n{k} += 1\n{g.turn(None,vs+[(k,"i",False)],depth+1,4)}\nend'
            if kind=='each': return f'(1..{R.randint(2,6)}).each {{ |{k}|\n{g.turn(None,vs+[(k,"i",False)],depth+1,4)}\n}}'
            ty,el=R.choice([(ARR,STR),(ROWS,ARR),(RECS,REC)]); o=g.pick(vs,ty)
            if o:
                x=g.id('x'); g.locked.append(o.split('.')[0]); fields=[(x+'.name',STR,False),(x+'.tags',ARR,False),(x+'.rows',ROWS,False)] if el==REC else []
                b=g.turn(None,vs+[(x,el,False)]+fields,depth+1,4); g.locked.pop()
                show=x if el!=REC else x+'.tags'
                return f'{o}.each {{ |{x}|\n{b}\nputs {show}\n}}'
        if depth<3 and g.budget>0 and R.random()<.1:
            # @( marks an argument that the second version of the program copies.
            z=R.random(); x,y=g.id('x'),g.id('y')
            me=g.pick(vs,REC,True)
            if me and R.random()<.3:
                # The block cannot use the variable that the method changes.
                others=[v for v in vs if v[0].split('.')[0]!=me]+[(x,STR,False)]
                return f'{me}.each_tag! {{ |{x}|\n{g.turn(g.s,others,depth+1,3)}\n{g.s(others)}\n}}'
            if z<.5:
                e=g.a(vs,1); g.locked.append(e.split('.')[0].split('[')[0]); i2=vs+[(x,ARR,False),(y,STR,False)]
                b=g.turn(lambda vs:g.a(vs,1),i2,depth+1,3); last=g.a(i2,1); g.locked.pop(); v=g.pick(vs,ARR,True)
                return f'{v+" = " if v else "ig2 = "}keep(@({e}), {R.randint(1,4)}) {{ |{x}, {y}|\n{b}\n{last}\n}}'
            if z<.8:
                e=g.q(vs); g.locked.append(e.split('.')[0].split('[')[0]); b=g.turn(lambda vs:'',vs+[(x,ARR,False)],depth+1,3); g.locked.pop()
                return f'walk(@@({e})) {{ |{x}|\n{b}\n}}'
            return f'begin\nguard({g.s(vs)}) {{ |{x}|\n{g.turn(g.s,vs+[(x,STR,False)],depth+1,3)}\nputs at([{x}], 0)[99] if {g.int(vs)} % 2 == 0\n{g.s(vs)}\n}}\nrescue => e\nputs e\nend'
        if depth<3 and g.budget>0 and r<.36:
            fail=R.choice(['raise '+g.s(vs),f'puts at([{g.s(vs)}, {g.s(vs)}], 0)[99]',f'puts {g.int(vs)} / 0'])
            return f'begin\n{g.stmts(vs,depth+1,3)}\n{fail} if {g.int(vs)} % 2 == 0\n{g.stmts(vs,depth+1,2)}\nrescue => e\nputs e\n{g.stmts(vs+[("e",STR,False)],depth+1,3)}\nend'
        if r<.4 and depth>0:
            v=g.id(); ty,f=R.choice([(STR,g.s),(ARR,g.a),(REC,g.c)]); e=f(vs); vs.append((v,ty,True))
            if ty==REC: vs+=g.fields(v)
            return f'{v} = {e}'
        if R.random()<.25 and any(v[0]=='o1' for v in vs) and (g.clash or not g.locked):
            v=R.choice(['e1','e2']); z=R.random()
            def new(vs):
                k=R.randint(0,3)
                return ['E.No',f'E.One({g.s(vs)})',f'E.Many({g.a(vs,1)}, {g.s(vs)})',f'E.Rows({g.q(vs)}, {R.choice(["nil",g.a(vs,1)])})'][k]
            if z<.3: return f'{v} = {new(vs)}'
            if z<.4: return f'{v} = {"e2" if v=="e1" else "e1"}'
            if g.budget>0:
                x,y=g.id('b'),g.id('b'); d=min(depth+1,3)
                return (f'{v if z<.7 else "ig"} = case {v}\nwhen No\n{g.stmts(vs,d,3)}\n{new(vs)}\nwhen One({x})\n{g.stmts(vs+[(x,STR,False)],d,3)}\nputs {x}\n{new(vs+[(x,STR,False)])}\n'
                        f'when Many({x}, {y})\n{g.stmts(vs+[(x,ARR,False),(y,STR,False)],d,3)}\nputs {x}\n{new(vs+[(x,ARR,False),(y,STR,False)])}\n'
                        f'when Rows({x}, {y})\n{g.stmts(vs+[(x,ROWS,False)],d,3)}\nputs {x}\nputs {y}\n{new(vs+[(x,ROWS,False)])}\nend')
        if R.random()<.2 and (g.clash or not g.locked):
            o=R.choice(['o1','o2']) if any(v[0]=='o1' for v in vs) else None; os_=R.choice(['os1','os2'])
            z=R.random()
            if o:
                if z<.2: return f'{o} = nil'
                if z<.4: return f'{o} = {g.a(vs)}'
                if z<.5: return f'{o} = {"o2" if o=="o1" else "o1"}'
                if z<.6: return f'{os_} = {R.choice([g.s(vs),"nil"])}'
                if z<.75: return f'if {o}\n{o}.push!({g.s(vs)}) if {o}.size < 9\n{o}[0] = {g.s(vs)}\nputs {o}.first\nend'
                if z<.68 and g.budget>0:
                    d=min(depth+1,3)
                    return f'case {o}\nwhen nil\n{g.stmts(vs,d,2)}\nelse\n{o}.push!({g.s(vs)}) if {o}.size < 9\nputs {o}\n{g.stmts(vs,d,2)}\nend\n{os_} = case {os_}\nwhen nil then {g.s(vs)}\nwhen {g.s(vs)}, "q1" then nil\nelse {os_} + "!"\nend\n{os_} = nil if ({os_} || "").size > 40'
                if z<.85: return f'a1 = {o} || {g.a(vs)}'
                if z<.93: return f'puts both({o} || ["none"], {g.block(vs+[("a1",ARR,True)],"a1",ARR)})' if g.budget>0 else f'puts {o}'
                return f'{o} = r1.find {{ |z| z.size > {R.randint(0,3)} }}'
        if R.random()<.18 and any(v[0]=='o1' for v in vs) and (g.clash or not g.locked):
            h,o=R.sample(['h1','h2'],2); k=f'"k#{{{g.int(vs)}}}"'; z=R.random()
            if z<.35: return f'{h}[{k}] = {g.a(vs)}'
            if z<.45: return f'{h}[{g.s(vs)}] = {g.a(vs)} if {h}.size < 12'
            if z<.55: return f'puts {h}.delete!({k})'
            if z<.62: return f'{h} = {o}'
            if z<.7: return f'a1 = {h}[{k}] || {g.a(vs)}'
            if z<.78: return f'{h} = {{{k} => {g.a(vs)}, "z" => {g.a(vs)}}}'
            if z<.86 or g.budget<=0: return f'puts {h}.values'
            x,y=g.id('b'),g.id('b')
            return f'{h}.each {{ |{x}, {y}|\n{g.turn(None,vs+[(x,STR,False),(y,ARR,False)],min(depth+1,3),3)}\nputs {x}\nputs {y}\n}}'
        if R.random()<.12 and any(v[0]=='o1' for v in vs) and (g.clash or not g.locked):
            a,b=R.sample(['t1','t2'],2); z=R.random()
            if z<.2: return f'{a} = Tree.Leaf({g.a(vs)})'
            if z<.35: return f'{a} = {b}'
            if z<.5: return f'{a} = Tree.Node({g.s(vs)}, [{a}, {b}]) if count({a}) + count({b}) < 40'
            if z<.53:
                x=g.id('x')
                return f'{a} = Tree.Node({g.s(vs)}, {g.a(vs,1)}.map {{ |{x}| planted({x}) }})'
            if z<.6: return f'{a} = Tree.Node({g.s(vs)}, ts) if ts.map {{ |x| count(x) }}.sum < 40'
            if z<.7: return f'ts.push!({a}) if ts.size < 4'
            if z<.8: return f'ts[0] = {a}'
            if z<.85 or g.budget<=0: return f'puts ts'
            x,y,k=g.id('b'),g.id('b'),g.id('b'); d=min(depth+1,3)
            return (f'{a} = case {a}\nwhen Leaf({x})\n{g.stmts(vs+[(x,ARR,False)],d,3)}\nputs {x}\nTree.Leaf({x} + ["l"][0...({x}.size < 9).to_s.size % 2])\n'
                    f'when Node({x}, {y})\n{y}.each {{ |{k}|\n{g.turn(None,vs+[(x,STR,False)],d,3)}\nputs {k}\n}}\nputs {x}\n{y}[0]\nend')
        if R.random()<.15 and any(v[1]==FN for v in vs) and not g.locked:
            f=R.choice(['f1','f2']); z=R.random()
            if z<.6: return f'{f} = {g.fn(vs)}'
            if z<.7: return f'fs.push!({f}) if fs.size < 5'
            if z<.8: return f'fs[0] = {g.fn(vs)}'
            if z<.9: return f'{f} = fs[{g.int(vs)} % fs.size]'
            return f'puts fs.map {{ |z| z.call({g.s(vs)}) }}'
        ty=R.choice([STR,STR,ARR,ARR,ARR,ROWS,REC,RECS]); v=g.pick(vs,ty,True)
        if not v: return f'puts {g.s(vs)}'
        if ty==STR: return f'{v} = {g.s(vs)}'
        z=R.random()
        if ty==ARR:
            if z<.3: return f'{v} = {g.a(vs)}'
            if z<.55: return f'{v}[{g.idx(vs)}] = {g.s(vs)}'
            if z<.8: return f'{v}.push!({g.s(vs)}) if {v}.size < 9'
            if z<.88: return f'{v}.pop! if {v}.size > 1'
            if z<.94 and g.budget>0:
                g.locked.append('*') ; o=g.pick(vs,ARR); e=g.block(vs,o,STR); g.locked.pop()
                return f'puts both({v}, {e})'
            return f'puts {v}[{g.idx(vs)}]'
        if ty==ROWS:
            if z<.2: return f'{v} = {g.q(vs)}'
            if z<.4: return f'{v}[{g.idx(vs)}] = {g.a(vs)}'
            if z<.6: return f'{v}[{g.idx(vs)}][0] = {g.s(vs)}'
            if z<.8: return f'{v}[0].push!({g.s(vs)}) if {v}[0].size < 9'
            if z<.9: return f'{v}.push!({g.a(vs)}) if {v}.size < 5'
            return f'{v}.pop! if {v}.size > 1'
        if ty==REC:
            if v=='self': return f'self.name = {g.s(vs)}'
            if z<.35: return f'{v} = {g.c(vs)}'
            return f'{v}.{R.choice(["churn!","swap!"])}({g.s(vs)}, {R.randint(1,4)})'
        if z<.3: return f'{v}[0] = {g.c(vs)}'
        if z<.6: return f'{v}[{g.idx(vs)}].{R.choice(["churn!","swap!"])}({g.s(vs)}, {R.randint(1,4)})'
        if z<.8: return f'{v}[0].tags[0] = {g.s(vs)}'
        return f'{v}.push!({g.c(vs)}) if {v}.size < 4'
    def fields(g,v): return [(v+'.name',STR,True),(v+'.tags',ARR,True),(v+'.rows',ROWS,True)]
    def program(g):
        me=[('self.'+n,t,True) for n,t in (('name',STR),('tags',ARR),('rows',ROWS))]+[('p',STR,False),('n','i',False)]
        m=[]
        for name in ('churn!','swap!'):
            g.budget=14; m.append(f'def {name}(p: String, n: Int)\ni = 0\nwhile i < n\ni += 1\n{g.turn(None,[v for v in me]+[("i","i",False)],2,4)}\nend\n{g.stmts(me,2,2)}\nend')
        # methods must not call each other forever
        body='\n'.join(m).replace('self.churn!','self.keep!')
        g.budget=45
        vs=[('f1',FN,True),('f2',FN,True),('o1','o',True),('s1',STR,True),('a1',ARR,True),('a2',ARR,True),('r1',ROWS,True),('c1',REC,True),('cs1',RECS,True)]+g.fields('c1')
        main='\n'.join(g.stmt(vs,0) for _ in range(7))
        return f'''enum Tree
Leaf(xs: [String])
Node(name: String, kids: [Tree])
end
def planted(name: String) -> Tree
Tree.Node(name + "!", [Tree.Leaf([name, name + "?"])])
end
def count(t: Tree) -> Int
case t
when Leaf(_) then 1
when Node(_, kids) then kids.map {{ |k| count(k) }}.sum + 1
end
end
enum E
No
One(s: String)
Many(xs: [String], s: String)
Rows(r: [[String]], o: [String]?)
end
struct Rec
name: String
tags: [String]
rows: [[String]]
def each_tag!(&block: String -> String)
i = 0
while i < tags.size
self.tags[i] = yield tags[i]
i += 1
end
self.name = "#{{name}}."[0..20]
end
{body}
end
def at(xs: [String], i: Int) -> String
xs[i % xs.size]
end
def row(xs: [[String]], i: Int) -> [String]
xs[i % xs.size]
end
def both(a: [String], b: [String]) -> String
"#{{a}} #{{b}}"
end
def dup(xs: [String]) -> [String]
xs
end
def dup2(xs: [[String]]) -> [[String]]
xs
end
def after(f: (String -> [String]), xs: [String]) -> (String -> [String])
->(s) {{ f.call(s)[0..2] + xs }}
end
def keep(xs: [String], n: Int, &block: [String], String -> [String]) -> [String]
best = xs
i = 0
while i < n
t = yield xs, at(xs, i)
return t + ["early"] if t.size > 2 && i > 1
best = t if t.size >= best.size
i += 1
end
puts xs
best
end
def walk(r: [T], &block: T -> Nil)
first = r[0]
r.each {{ |x| yield x }}
puts first
yield first
puts r
end
def guard(s: String, &block: String -> String) -> String
begin
out = yield s + "g"
out + s
rescue => e
puts "guard #{{e}} #{{s}}"
raise
end
end
ig2 = ["i#{{1}}"]
t1 = Tree.Leaf(["t#{{1}}"])
t2 = Tree.Node("u#{{1}}", [t1, Tree.Leaf(["v#{{1}}"])])
ts = [t2]
f1: (String -> [String]) = ->(x) {{ [x, "f#{{1}}"] }}
f2 = after(f1, ["g#{{1}}"])
fs = [f1]
e1 = E.No
e2 = E.Many(["e#{{1}}"], "f#{{1}}")
ig = E.No
h1: {{String => [String]}} = {{}}
h2 = {{"k1" => ["h#{{1}}"], "k2" => ["h#{{2}}", "h#{{3}}"]}}
o1: [String]? = nil
o2: [String]? = ["o#{{1}}"]
os1: String? = nil
os2: String? = "q#{{1}}"
s1 = "s#{{1}}"
a1 = ["a#{{1}}", "a#{{2}}"]
a2 = ["b#{{1}}"]
r1 = [["r#{{1}}"], ["r#{{2}}", "r#{{3}}"]]
c1 = Rec.new("c#{{1}}", ["t#{{1}}", "t#{{2}}"], [["u#{{1}}"]])
cs1 = [c1, Rec.new("d#{{1}}", ["w#{{1}}"], [["x#{{1}}"]])]
{main}
puts h1
puts h2
puts t1
puts t2
puts ts
puts e1
puts e2
puts ig
puts o1
puts o2
puts "#{{os1}} #{{os2}}"
puts s1
puts a1
puts a2
puts r1
puts c1
puts cs1
puts f1.call("end")
puts f2.call("end")
puts fs.map {{ |f| f.call("end") }}
'''

def run(file, env):
    p = subprocess.run([LUME, 'run', file], capture_output=True, timeout=5, env=env)
    return p.returncode, p.stdout + p.stderr


stats, bad = collections.Counter(), []


def one(seed):
    file = DIR / f'{seed}.lume'
    source = G(seed, seed % 3 != 0).program()
    file.write_text(source.replace('@', ''))
    try:
        normal, debug = run(file, {}), run(file, {'LUME_ARENA_DEBUG': '1'})
        if '@' in source and normal == debug:
            file.write_text(source.replace('@@(', 'dup2(').replace('@(', 'dup('))
            debug = run(file, {})
            stats['with blocks'] += 1
    except subprocess.TimeoutExpired:
        stats['too slow'] += 1
        file.unlink()
        return
    if normal != debug or normal[0] not in (0, 1):
        bad.append(file)
        return
    last = normal[1].rstrip().split(b'\n')[-1].decode(errors='replace')
    stats['ok' if normal[0] == 0 else 'stopped' if last.startswith('error') else 'rejected'] += 1
    if normal[0] == 1 and 'is recursive' not in last:
        stats[last.split(': ', 1)[-1][:70]] += 1
    file.unlink()


end, seed = time.time() + SECONDS, SEED
with ThreadPoolExecutor(WORKERS) as pool:
    while time.time() < end:
        list(pool.map(one, range(seed, seed + 50)))
        seed += 50
print(seed - SEED, 'programs', dict(stats))
print(len(bad), 'differences', *bad[:10])
if not bad:
    DIR.rmdir()
sys.exit(bool(bad))
