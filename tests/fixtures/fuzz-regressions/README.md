# Inputs a fuzzer found

One directory per `rust/fuzz` target, named for that target. Every file in one
is bytes that **crashed, hung or exhausted the process** before the fix beside
it landed, minimised with `cargo +nightly fuzz tmin` and checked in here.

`rust/tests/fuzz_regressions.rs` replays all of them on stable, in the ordinary
`cargo test` gate. That is the point: a finding that lives only in
`fuzz/artifacts/` is protected by whoever remembers to run the fuzzer, and a
finding that lives here is protected by every push.

Add one by copying the minimised file in and naming it for the bug — the file
name is what a failure prints, so `mulrk-short-payload` is worth more than a
hash.
