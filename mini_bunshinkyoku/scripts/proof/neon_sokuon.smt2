; Model: pending written closures counted before a following spoken mora.
; Rust tests exercise actual expressions, source clock and selected live route.
(set-logic QF_LIA)
(declare-const n Int)
(declare-const emitted Int)
; Old Boolean saturates at 1: exhibit lost mora for two consecutive closures.
(push)
(assert (= n 2))
(assert (not (= n (ite (> n 0) 1 0))))
(check-sat)
(pop)
; Invariant: emitted + pending equals written closures. One input increments both
; the count of written closures and the pending counter.
(declare-const written Int)
(push)
(assert (and (>= n 0) (>= emitted 0) (= (+ emitted n) written)))
(assert (distinct (+ emitted (+ n 1)) (+ written 1)))
(check-sat)
(pop)
; Flushing the run emits one slot for each extra closure and one for the final.
(define-fun extra () Int (ite (> n 0) (- n 1) 0))
(define-fun last () Int (ite (> n 0) 1 0))
(push)
(assert (>= n 0))
(assert (distinct (+ extra last) n))
(check-sat)
(pop)
; With positive (>=1 tick) closure intervals, consecutive extra slots remain ordered.
(declare-const t Int)
(declare-const dt Int)
(push)
(assert (>= dt 1))
(assert (>= t (+ t dt)))
(check-sat)
(pop)
