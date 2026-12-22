; z3 mini_bunshinkyoku/scripts/proof/neon_pause.smt2
; Scope: U+2026 -> U+3002 after the existing normalization, before mora parsing.
; This is a per-UTF-16-unit homomorphism (literal replaceAll).
; The unit results extend by concatenation/induction to a whole normalized input.
; The Rust regression tests separately exercise PCM, mora clock, and live route.
(set-logic QF_BV)
(define-fun ellipsis () (_ BitVec 16) #x2026)
(define-fun period () (_ BitVec 16) #x3002)
(define-fun norm ((u (_ BitVec 16))) (_ BitVec 16)
  (ite (= u ellipsis) period u))
(declare-const u (_ BitVec 16))
(push)
; No unit other than ellipsis may change.
(assert (and (distinct u ellipsis) (distinct (norm u) u)))
(check-sat)
(pop)
(push)
; Ellipsis and period must reach the parser as the same unit.
(assert (distinct (norm ellipsis) (norm period)))
(check-sat)
(pop)
(push)
; Normalizing twice must not change anything further.
(assert (distinct (norm (norm u)) (norm u)))
(check-sat)
(pop)
