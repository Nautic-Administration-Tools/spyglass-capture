;; Inverts colour and keeps alpha. One 32-bit xor per pixel.
(module
  (import "spyglass-0.1" "width" (func $width (result i32)))
  (import "spyglass-0.1" "read_rows" (func $read (param i32 i32 i32)))
  (import "spyglass-0.1" "write_rows" (func $write (param i32 i32 i32)))
  ;; One row of at most 65,535 pixels.
  (memory (export "memory") 4)
  (func (export "effect_invert") (param $y i32) (param $count i32)
    (local $end i32) (local $p i32) (local $bytes i32)
    (local.set $end (i32.add (local.get $y) (local.get $count)))
    (local.set $bytes (i32.shl (call $width) (i32.const 2)))
    (loop $rows
      (call $read (local.get $y) (i32.const 1) (i32.const 0))
      (local.set $p (i32.const 0))
      (loop $pixels
        (i32.store (local.get $p) (i32.xor (i32.load (local.get $p)) (i32.const 0x00ffffff)))
        (local.set $p (i32.add (local.get $p) (i32.const 4)))
        (br_if $pixels (i32.lt_u (local.get $p) (local.get $bytes))))
      (call $write (local.get $y) (i32.const 1) (i32.const 0))
      (local.set $y (i32.add (local.get $y) (i32.const 1)))
      (br_if $rows (i32.lt_u (local.get $y) (local.get $end))))))
