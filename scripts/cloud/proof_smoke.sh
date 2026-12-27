#!/usr/bin/env bash
# Exercise the installed provers on disposable fixtures, independent of the checkout.
set -euo pipefail
export CARGO_NET_OFFLINE=true
work=$(mktemp -d "${TMPDIR:-/tmp}/mirelle-proof.XXXXXXXX")
work=$(realpath -- "$work")
trap 'rm -rf -- "$work"' EXIT
cd "$work"

printf '%s\n' '(declare-const x Int)' '(assert (<= (+ x 1) x))' '(check-sat)' |
    z3 -in | grep -x unsat

cat >bounded.rs <<'RS'
#[kani::proof]
fn commutes() {
    let (x, y): (u8, u8) = (kani::any(), kani::any());
    assert_eq!(x.min(y), y.min(x));
}
RS
kani bounded.rs --harness commutes

cat >check.c <<'C'
#include <assert.h>
unsigned nondet_uint(void);
int main(void) {
    unsigned x = nondet_uint(), y = nondet_uint();
    unsigned m = x < y ? x : y;
    assert(m <= x && m <= y);
}
C
cbmc check.c
case "${MIRELLE_PROFILE:-full}" in
    core) exit 0 ;;
    full) ;;
    *)
        echo 'Expected MIRELLE_PROFILE=core or full' >&2
        exit 2
        ;;
esac

cat >smaller.c <<'C'
#include <stddef.h>
/*@ requires \valid(p);
    assigns *p;
    ensures *p == (a < b ? a : b);
*/
void smaller(unsigned int *p, unsigned int a, unsigned int b) {
    *p = a < b ? a : b;
}
C
# WP may return zero even with unproved goals. Check the proof summary too.
frama-c -wp -wp-rte -wp-prover qed smaller.c 2>&1 | tee wp.log
awk '/^\[wp\][[:space:]]+Proved goals:/ {n++; if ($4+0 < 1 || $5 != "/" || $4 != $6) bad=1}
     END {exit !(n == 1 && !bad)}' wp.log

echo 'example (n : Nat) : n + 1 > n := Nat.lt_succ_self n' >Smoke.lean
lean Smoke.lean
cat >verify.rs <<'RS'
use vstd::prelude::*;
verus! { proof fn ok(n: int) ensures n + 1 > n {} }
fn main() {}
RS
verus verify.rs

# Use the same dependency-free Rust function for both translations.
mkdir src
echo 'pub fn first(x: u32, y: u32) -> u32 { if x < y { x } else { y } }' >src/lib.rs
cat >Cargo.toml <<'TOML'
[package]
name = "hello"
version = "0.1.0"
edition = "2021"
[workspace]
TOML
# Test Lean extraction only. Building that project separately needs Lake dependencies.
cargo hax into lean --charon-args=--sysroot=default
grep -q 'def first' proofs/lean/Hello/Extraction/Funs.lean

cp src/lib.rs smoke.rs
charon rustc --preset=aeneas --sysroot default -- --crate-type=lib smoke.rs
aeneas -no-progress-bar -backend fstar smoke.llbc
cat >Check.fst <<'FSTAR'
module Check
open Primitives
let commutes (x y : u32) : Lemma (Smoke.first x y == Smoke.first y x) = ()
FSTAR
fstar.exe Smoke.fst Check.fst
