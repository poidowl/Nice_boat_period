# Summit MC: the same mora in audio and mouth timing

Run `z3 proofs/summit_mc_mora.smt2` from `mini_bunshinkyoku`.
Expected: `sat` for the old counterexample, then four `unsat` results.
Checked with Z3 4.15.4. No solver is used during the broadcast.

The proof is about the boundary **after a reading has been accepted**. It
models the old two-parser mismatch, proves that the two projections of one
timed mora plan have the same ordered identities, and checks the small-kana
admission rule for ウィ and ウェ. The sequence argument uses an empty base
and an arbitrary append step, not a maximum utterance length.

The Rust connection is structural: `summit_kana::score` emits each recognized
mora's source span and timing together; `summit::timed` reads those records
directly for the mouth and subtitle timing, instead of parsing an additional
mora list. Rust integration tests check the actual live-host caller, not just
the model. This does not prove that the entire Rust implementation refines
the model, that arbitrary kanji have a reading, that every reading meets
score/mask constraints, or that the resulting voice sounds good.
