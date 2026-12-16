; Summit MC: formal model of the handoff from one timed mora plan.
; Check with: z3 proofs/summit_mc_mora.smt2
; Expected results, in order: sat, unsat, unsat, unsat, unsat.
; "mora" here means an item in the pronunciation plan, not a fixed duration.
(set-logic ALL)
(declare-datatypes () ((Mora (mora (sourceStart Int) (sourceEnd Int)
                                   (startFrame Int) (endFrame Int)))))
(declare-const audio (Seq Mora))
(declare-const mouth (Seq Mora))
(declare-const m Mora)
(declare-const preceding Int)
(declare-const isPause Bool)

; Counterexample to the old contract. Given n equal prior moras, the old
; Summit parser merged ねぇ into one; the mouth parser expanded it into two.
; The live-caller Rust regression independently reproduces the actual failure.
(echo "old two-parser contract: counterexample")
(push)
(assert (>= preceding 0))
(assert (not (= (+ preceding 1) (+ preceding 2))))
(check-sat)
(pop)

; Empty timed plan: both projections are empty before reading any unit.
(echo "shared plan: induction base")
(push)
(assert (= audio (as seq.empty (Seq Mora))))
(assert (= mouth (as seq.empty (Seq Mora))))
(assert (not (= audio mouth)))
(check-sat)
(pop)

; Step: pauses emit no timed mora; a non-pause emits exactly the same record
; to both projections. Identity and order follow, not just equal lengths.
; Base + this step cover every finite number of already-accepted units.
(echo "shared plan: induction step, identity and order")
(push)
(assert (= audio mouth))
(assert (not (=
  (ite isPause audio (seq.++ audio (seq.unit m)))
  (ite isPause mouth (seq.++ mouth (seq.unit m))))))
(check-sat)
(pop)

; The actual Summit hook applies the conjunction below for small kana.
; A preceding bare う with small ぃ or ぇ is accepted as the W series.
(declare-const prevCv Bool)
(declare-const prevPal Bool)
(declare-const prevHasConsonant Bool)
(declare-const isLoanwordW Bool)
(define-fun attachSmall () Bool
  (and prevCv (not prevPal) (or prevHasConsonant isLoanwordW)))
(echo "ウィ/ウェ: cannot fail the small-kana attachment rule")
(push)
(assert prevCv)
(assert (not prevPal))
(assert (not prevHasConsonant))
(assert isLoanwordW)
(assert (not attachSmall))
(check-sat)
(pop)

; This does not allow arbitrary small vowels after an unattached vowel.
(echo "other unattached small kana: still rejected")
(push)
(assert (not prevHasConsonant))
(assert (not isLoanwordW))
(assert attachSmall)
(check-sat)
(pop)
