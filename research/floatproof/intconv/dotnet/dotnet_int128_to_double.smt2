; .NET explicit operator double(Int128): result != correctly rounded value
(set-logic QF_FPBV)
(declare-const x (_ BitVec 128))
(define-fun neg () Bool (bvslt x #x00000000000000000000000000000000))
(define-fun mag () (_ BitVec 128) (ite neg (bvneg x) x))
(define-fun u () (_ FloatingPoint 11 53) (ite (= ((_ extract 127 64) mag) #x0000000000000000) ((_ to_fp_unsigned 11 53) RNE ((_ extract 63 0) mag)) (ite (= (bvlshr ((_ extract 127 64) mag) #x0000000000000028) #x0000000000000000) (fp.add RNE (fp.sub RNE ((_ to_fp 11 53) (bvor #x4330000000000000 (bvlshr (bvshl ((_ extract 63 0) mag) #x000000000000000c) #x000000000000000c))) ((_ to_fp 11 53) #x4330000000000000)) (fp.sub RNE ((_ to_fp 11 53) (bvor #x4670000000000000 ((_ extract 63 0) (bvlshr mag #x00000000000000000000000000000034)))) ((_ to_fp 11 53) #x4670000000000000))) (fp.add RNE (fp.sub RNE ((_ to_fp 11 53) (bvor #x44b0000000000000 (bvor (bvlshr ((_ extract 63 0) (bvlshr mag #x0000000000000000000000000000000c)) #x000000000000000c) (bvand ((_ extract 63 0) mag) #x0000000000ffffff)))) ((_ to_fp 11 53) #x44b0000000000000)) (fp.sub RNE ((_ to_fp 11 53) (bvor #x47f0000000000000 (bvlshr ((_ extract 127 64) mag) #x000000000000000c))) ((_ to_fp 11 53) #x47f0000000000000))))))
(define-fun got () (_ FloatingPoint 11 53) (ite neg (fp.neg u) u))
(assert (not (= got ((_ to_fp 11 53) RNE x))))
(check-sat)
