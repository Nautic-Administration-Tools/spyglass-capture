;; Blends each pixel with the colour setting "color" by the slider "strength" (0 to 100).
(module
  (import "spyglass-0.1" "width" (func $width (result i32)))
  (import "spyglass-0.1" "read_rows" (func $read (param i32 i32 i32)))
  (import "spyglass-0.1" "write_rows" (func $write (param i32 i32 i32)))
  (import "spyglass-0.1" "setting_number" (func $number (param i32 i32) (result f64)))
  (memory (export "memory") 5)
  (data (i32.const 0) "strengthcolor")
  (func $mix (param $p i32) (param $c i32) (param $s i32)
    (i32.store8 (local.get $p)
      (i32.div_u
        (i32.add
          (i32.mul (i32.load8_u (local.get $p)) (i32.sub (i32.const 100) (local.get $s)))
          (i32.mul (i32.and (local.get $c) (i32.const 255)) (local.get $s)))
        (i32.const 100))))
  (func (export "effect_tint") (param $y i32) (param $count i32)
    (local $end i32) (local $p i32) (local $stop i32) (local $s i32) (local $c i32)
    (local.set $s (i32.trunc_f64_u (call $number (i32.const 0) (i32.const 8))))
    (local.set $c (i32.trunc_f64_u (call $number (i32.const 8) (i32.const 5))))
    (local.set $end (i32.add (local.get $y) (local.get $count)))
    (local.set $stop (i32.add (i32.const 64) (i32.shl (call $width) (i32.const 2))))
    (loop $rows
      (call $read (local.get $y) (i32.const 1) (i32.const 64))
      (local.set $p (i32.const 64))
      (loop $pixels
        (call $mix (local.get $p) (i32.shr_u (local.get $c) (i32.const 24)) (local.get $s))
        (call $mix (i32.add (local.get $p) (i32.const 1)) (i32.shr_u (local.get $c) (i32.const 16)) (local.get $s))
        (call $mix (i32.add (local.get $p) (i32.const 2)) (i32.shr_u (local.get $c) (i32.const 8)) (local.get $s))
        (local.set $p (i32.add (local.get $p) (i32.const 4)))
        (br_if $pixels (i32.lt_u (local.get $p) (local.get $stop))))
      (call $write (local.get $y) (i32.const 1) (i32.const 64))
      (local.set $y (i32.add (local.get $y) (i32.const 1)))
      (br_if $rows (i32.lt_u (local.get $y) (local.get $end))))))
