; Scope: one emitted Unicode codepoint in any final spool string.
; A string is accepted iff ALL its codepoints satisfy valid.
; Thus an arbitrary-length string fails if it contains a bad witness.
(set-logic QF_LIA)
(declare-const c Int)
(define-fun domain () Bool (and (<= 0 c) (<= c 1114111)))
(define-fun bad () Bool (or (= c 65533) (and (<= 55296 c) (<= c 57343))))
(define-fun valid () Bool (and domain (not bad)))
; Old Unicode-unaware gate permits a bad witness.
(push)
(assert domain)
(assert bad)
(check-sat)
(get-value (c))
(pop)
; Final field gate: no emitted character can be a bad witness.
(push)
(assert valid)
(assert bad)
(check-sat)
(pop)
; A non-corrupt scalar (including CJK and emoji) cannot be rejected by this gate.
(push)
(assert domain)
(assert (not bad))
(assert (not valid))
(check-sat)
(pop)
