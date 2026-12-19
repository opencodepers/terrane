;; Terrane example plugin: terrain terraces plus a seeded triangular ripple.
;;
;; ABI v1:
;;   memory exported as "memory"; heights are little-endian f32 at offset 0,
;;   row-major width*height.
;;   terrane_abi_version() -> i32 returns 1.
;;   terrane_apply(width, height, seed, strength, frequency, aux_a, aux_b) -> i32
;;     returns 0 on success and a non-zero code on bad input.
;;
;; Parameters:
;;   strength   blend amount toward the terraced shape (and ripple weight)
;;   frequency  ripple cycles per cell
;;   aux_a      number of terrace levels (values below 1 are clamped to 1)
;;   aux_b      ripple amplitude in normalized height
(module
  (memory (export "memory") 16)
  (func (export "terrane_abi_version") (result i32)
    i32.const 1)
  (func (export "terrane_apply")
    (param $w i32) (param $h i32) (param $seed i64)
    (param $strength f32) (param $freq f32) (param $aux_a f32) (param $aux_b f32)
    (result i32)
    (local $x i32) (local $y i32) (local $i i32) (local $cells i32) (local $addr i32)
    (local $px f32) (local $py f32) (local $height f32) (local $levels f32)
    (local $phase f32) (local $t f32) (local $frac f32) (local $tri f32)
    (local $terraced f32) (local $out f32)
    (if (i32.le_s (local.get $w) (i32.const 1)) (then (return (i32.const 1))))
    (if (i32.le_s (local.get $h) (i32.const 1)) (then (return (i32.const 1))))
    (if (f32.lt (local.get $strength) (f32.const -10.0)) (then (return (i32.const 2))))
    (if (f32.gt (local.get $strength) (f32.const 10.0)) (then (return (i32.const 2))))
    (if (f32.lt (local.get $freq) (f32.const 0.0)) (then (return (i32.const 3))))
    (if (f32.gt (local.get $freq) (f32.const 100.0)) (then (return (i32.const 3))))
    (local.set $cells (i32.mul (local.get $w) (local.get $h)))
    (local.set $levels (f32.max (local.get $aux_a) (f32.const 1.0)))
    (local.set $phase
      (f32.mul (f32.convert_i64_s (i64.rem_s (local.get $seed) (i64.const 1000))) (f32.const 0.001)))
    (local.set $i (i32.const 0))
    (block $done
      (loop $loop
        (br_if $done (i32.ge_s (local.get $i) (local.get $cells)))
        (local.set $addr (i32.shl (local.get $i) (i32.const 2)))
        (local.set $height (f32.load (local.get $addr)))
        ;; Terrace: round(height * levels) / levels.
        (local.set $terraced
          (f32.div
            (f32.floor (f32.add (f32.mul (local.get $height) (local.get $levels)) (f32.const 0.5)))
            (local.get $levels)))
        ;; Seeded triangular ripple along a diagonal direction.
        (local.set $x (i32.rem_s (local.get $i) (local.get $w)))
        (local.set $y (i32.div_s (local.get $i) (local.get $w)))
        (local.set $px (f32.convert_i32_s (local.get $x)))
        (local.set $py (f32.convert_i32_s (local.get $y)))
        (local.set $t
          (f32.add
            (f32.add (f32.mul (local.get $px) (local.get $freq))
                     (f32.mul (local.get $py) (f32.mul (local.get $freq) (f32.const 0.7))))
            (local.get $phase)))
        (local.set $frac (f32.sub (local.get $t) (f32.floor (local.get $t))))
        (local.set $tri
          (f32.sub (f32.const 1.0) (f32.abs (f32.sub (f32.mul (local.get $frac) (f32.const 2.0)) (f32.const 1.0)))))
        ;; out = height + strength * (terraced - height) + strength * aux_b * (2*tri - 1)
        (local.set $out
          (f32.add
            (f32.add (local.get $height)
                     (f32.mul (local.get $strength)
                              (f32.sub (local.get $terraced) (local.get $height))))
            (f32.mul (f32.mul (local.get $strength) (local.get $aux_b))
                     (f32.sub (f32.mul (local.get $tri) (f32.const 2.0)) (f32.const 1.0)))))
        (local.set $out (f32.max (f32.const 0.0) (f32.min (f32.const 1.0) (local.get $out))))
        (f32.store (local.get $addr) (local.get $out))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $loop)))
    (i32.const 0))
)
