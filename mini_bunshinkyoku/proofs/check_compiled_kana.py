#!/usr/bin/env python3
"""Check the real Rust small-kana predicate via its optimized LLVM IR.
Requires rustc (checked with 1.100.1) and Python z3-solver (4.15.4).
Intentionally fails if the compiler emits an instruction we do not model.
"""
import pathlib
import re
import subprocess
import tempfile
import z3 as z

ROOT = pathlib.Path(__file__).resolve().parents[1]
WRAPPER = """#![allow(dead_code)]
mod prod {
    include!("production.rs");
    #[no_mangle]
    pub extern "C" fn summit_attach(cv: bool, consonant: bool, pal: bool, u: bool, small: u32) -> bool {
        let Some(ch) = char::from_u32(small) else { return false; };
        attach_small_kana(&Unit {
            kind: if cv { Cv } else { N },
            c: if consonant { C::K } else { C::None },
            v: None,
            pal,
            mark: if u { 'う' } else { 'あ' },
            source_start: 0,
            source_end: 3,
        }, ch)
    }
}
"""
with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    src = (ROOT / "src/kuda/summit_kana.rs").read_text()
    (tmp / "production.rs").write_text(re.sub(r"\A//!", "//", src))
    (tmp / "wrapper.rs").write_text(WRAPPER)
    subprocess.run(["rustc", "--edition=2021", "-O", "--crate-type=lib",
                    "--emit=llvm-ir", "wrapper.rs", "-o", "wrapper.ll"], cwd=tmp, check=True)
    ir = (tmp / "wrapper.ll").read_text().split("@summit_attach(", 1)[1]
    signature, ir = ir.split("{\n", 1)
    ir = ir.split("\n}", 1)[0]

arg_names = re.findall(r"%[\w.]+", signature.split(")", 1)[0])
cv, consonant, pal, u = z.Bools("cv consonant pal u")
small = z.BitVec("small", 32)
args = dict(zip(arg_names, (cv, consonant, pal, u, small), strict=True))
blocks = {}
for line in ir.splitlines():
    line = line.split(";", 1)[0].strip()
    if line.endswith(":"):
        ops = blocks.setdefault(line[:-1], [])
    elif line:
        ops.append(line)

def value(text, bits, env):
    if text.startswith("%"):
        return env[text]
    if bits == 1:
        assert text in ("true", "false", "0", "1"), text
        return z.BoolVal(text in ("true", "1"))
    return z.BitVecVal(int(text), bits)

def execute(block, predecessor, path, env, visited):
    assert block not in visited, "unexpected loop in compiler output"
    visited = visited | {block}
    env = env.copy()
    for ins in blocks[block]:
        if ins.startswith("br label %"):
            return execute(ins.split("%")[-1], block, path, env, visited)
        if m := re.fullmatch(r"br i1 (\S+), label %(\S+), label %(\S+)", ins):
            a, yes, no = m.groups()
            flag = value(a, 1, env)
            return (execute(yes, block, z.And(path, flag), env, visited)
                    + execute(no, block, z.And(path, z.Not(flag)), env, visited))
        if m := re.fullmatch(r"ret i1 (\S+)", ins):
            return [(path, value(m[1], 1, env))]
        if m := re.fullmatch(r"(?:tail )?call void @llvm.assume\(i1 (\S+)\)", ins):
            path = z.And(path, value(m[1], 1, env))
            continue
        dest, rhs = ins.split(" = ", 1)
        if m := re.fullmatch(r"(xor|and|or|add)(?: nsw)? i(1|32) (\S+), (\S+)", rhs):
            op, bits, a, b = m.groups()
            a, b = value(a, int(bits), env), value(b, int(bits), env)
            if int(bits) == 1:
                out = {"xor": z.Xor, "and": z.And, "or": z.Or}[op](a, b)
            else:
                out = {"xor": lambda: a ^ b, "and": lambda: a & b, "or": lambda: a | b,
                       "add": lambda: a + b}[op]()
                if " nsw " in rhs:
                    path = z.And(path, z.BVAddNoOverflow(a, b, True), z.BVAddNoUnderflow(a, b))
        elif m := re.fullmatch(r"icmp (eq|ult) i(1|32) (\S+), (\S+)", rhs):
            op, bits, a, b = m.groups()
            a, b = value(a, int(bits), env), value(b, int(bits), env)
            out = a == b if op == "eq" else z.ULT(a, b)
        elif m := re.fullmatch(r"select i1 (\S+), i1 (\S+), i1 (\S+)", rhs):
            out = z.If(*(value(x, 1, env) for x in m.groups()))
        elif rhs.startswith("phi i1 "):
            incoming = re.findall(r"\[\s*(\S+), %(\S+)\s*\]", rhs)
            out = value(dict((label, val) for val, label in incoming)[predecessor], 1, env)
        else:
            raise ValueError(f"unmodeled LLVM instruction: {ins}")
        env[dest] = out
    raise ValueError(f"block {block} had no terminator")

paths = execute(next(iter(blocks)), "", z.BoolVal(True), args, set())
defined = z.Or(*(path for path, _ in paths))
accept = z.Or(*(z.And(path, returned) for path, returned in paths))
scalar = z.And(z.ULT(small, 0x110000), z.Or(z.ULT(small, 0xd800), z.UGE(small, 0xe000)))
spec = z.And(scalar, cv, z.Not(pal),
             z.Or(consonant, z.And(u, z.Or(small == ord("ぃ"), small == ord("ぇ")))))

def check(name, formula, expected):
    solver = z.Solver()
    solver.add(formula)
    found = solver.check()
    assert found == expected, (name, found, solver.model() if found == z.sat else "")
    print(f"{name}: {found}")

check("all input bit patterns have a defined return", z.Not(defined), z.unsat)
check("compiled implementation differs from the exact attachment spec", accept != spec, z.unsat)
check("compiled rule rejects vowel ウ + small ォ",
      z.And(cv, z.Not(consonant), z.Not(pal), u, small == ord("ぉ"), z.Not(accept)), z.sat)
