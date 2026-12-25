;; Box blur with the slider "radius": running sums, first along rows and then along columns.
;; Edges repeat. Works in parts of 64 rows, so memory use does not depend on the height.
(module
  (import "spyglass-0.1" "width" (func $width (result i32)))
  (import "spyglass-0.1" "height" (func $height (result i32)))
  (import "spyglass-0.1" "read_rows" (func $read (param i32 i32 i32)))
  (import "spyglass-0.1" "write_rows" (func $write (param i32 i32 i32)))
  (import "spyglass-0.1" "setting_number" (func $number (param i32 i32) (result f64)))
  (memory (export "memory") 1)
  (data (i32.const 0) "radius")
  (global $r (mut i32) (i32.const 0))
  (global $n (mut i32) (i32.const 0))
  (global $stride (mut i32) (i32.const 0))
  (func $clamp (param $v i32) (param $top i32) (result i32)
    (if (i32.lt_s (local.get $v) (i32.const 0)) (then (return (i32.const 0))))
    (select (local.get $top) (local.get $v) (i32.gt_s (local.get $v) (local.get $top))))
  ;; One channel of one row, from $src to $dst.
  (func $line (param $src i32) (param $dst i32)
    (local $i i32) (local $sum i32) (local $last i32)
    (local.set $last (i32.sub (global.get $stride) (i32.const 4)))
    (local.set $i (i32.sub (i32.const 0) (global.get $r)))
    (loop $start
      (local.set $sum (i32.add (local.get $sum) (i32.load8_u (i32.add (local.get $src)
        (call $clamp (i32.shl (local.get $i) (i32.const 2)) (local.get $last))))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br_if $start (i32.le_s (local.get $i) (global.get $r))))
    (local.set $i (i32.const 0))
    (loop $pixels
      (i32.store8 (i32.add (local.get $dst) (local.get $i)) (i32.div_u (local.get $sum) (global.get $n)))
      (local.set $sum (i32.sub
        (i32.add (local.get $sum) (i32.load8_u (i32.add (local.get $src) (call $clamp
          (i32.add (local.get $i) (i32.shl (i32.add (global.get $r) (i32.const 1)) (i32.const 2))) (local.get $last)))))
        (i32.load8_u (i32.add (local.get $src) (call $clamp
          (i32.sub (local.get $i) (i32.shl (global.get $r) (i32.const 2))) (local.get $last))))))
      (local.set $i (i32.add (local.get $i) (i32.const 4)))
      (br_if $pixels (i32.lt_u (local.get $i) (global.get $stride)))))
  (func (export "effect_blur") (param $first i32) (param $count i32)
    (local $end i32) (local $rows i32) (local $i i32) (local $k i32) (local $sum i32)
    (local $line i32) (local $sums i32) (local $buffer i32) (local $row i32) (local $add i32) (local $drop i32)
    (global.set $r (i32.trunc_f64_u (call $number (i32.const 0) (i32.const 6))))
    (global.set $n (i32.add (i32.shl (global.get $r) (i32.const 1)) (i32.const 1)))
    (global.set $stride (i32.shl (call $width) (i32.const 2)))
    ;; Layout: one input row, one output row, 32-bit column sums, then the blurred rows.
    (local.set $line (i32.add (i32.const 64) (global.get $stride)))
    (local.set $sums (i32.add (local.get $line) (global.get $stride)))
    (local.set $buffer (i32.add (local.get $sums) (i32.shl (global.get $stride) (i32.const 2))))
    (drop (memory.grow (i32.add (i32.const 1) (i32.shr_u (i32.add (local.get $buffer)
      (i32.mul (global.get $stride) (i32.add (i32.const 65) (global.get $n)))) (i32.const 16)))))
    (local.set $end (i32.add (local.get $first) (local.get $count)))
    (loop $parts
      (local.set $rows (i32.sub (local.get $end) (local.get $first)))
      (if (i32.gt_u (local.get $rows) (i32.const 64)) (then (local.set $rows (i32.const 64))))
      (memory.fill (local.get $sums) (i32.const 0) (i32.shl (global.get $stride) (i32.const 2)))
      ;; Read and blur along rows; the first $n rows also start the column sums.
      (local.set $i (i32.const 0))
      (loop $load
        (call $read (call $clamp
            (i32.add (i32.sub (local.get $first) (global.get $r)) (local.get $i))
            (i32.sub (call $height) (i32.const 1)))
          (i32.const 1) (i32.const 64))
        (local.set $row (i32.add (local.get $buffer) (i32.mul (local.get $i) (global.get $stride))))
        (call $line (i32.const 64) (local.get $row))
        (call $line (i32.const 65) (i32.add (local.get $row) (i32.const 1)))
        (call $line (i32.const 66) (i32.add (local.get $row) (i32.const 2)))
        (call $line (i32.const 67) (i32.add (local.get $row) (i32.const 3)))
        (if (i32.lt_u (local.get $i) (global.get $n)) (then
          (local.set $k (i32.const 0))
          (loop $start
            (local.set $add (i32.add (local.get $sums) (i32.shl (local.get $k) (i32.const 2))))
            (i32.store (local.get $add) (i32.add (i32.load (local.get $add))
              (i32.load8_u (i32.add (local.get $row) (local.get $k)))))
            (local.set $k (i32.add (local.get $k) (i32.const 1)))
            (br_if $start (i32.lt_u (local.get $k) (global.get $stride))))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br_if $load (i32.lt_u (local.get $i) (i32.add (local.get $rows) (global.get $n)))))
      ;; Along columns.
      (local.set $i (i32.const 0))
      (loop $out
        (local.set $drop (i32.add (local.get $buffer) (i32.mul (local.get $i) (global.get $stride))))
        (local.set $add (i32.add (local.get $drop) (i32.mul (global.get $n) (global.get $stride))))
        (local.set $k (i32.const 0))
        (loop $bytes
          (local.set $row (i32.add (local.get $sums) (i32.shl (local.get $k) (i32.const 2))))
          (local.set $sum (i32.load (local.get $row)))
          (i32.store8 (i32.add (local.get $line) (local.get $k)) (i32.div_u (local.get $sum) (global.get $n)))
          (i32.store (local.get $row) (i32.sub
            (i32.add (local.get $sum) (i32.load8_u (i32.add (local.get $add) (local.get $k))))
            (i32.load8_u (i32.add (local.get $drop) (local.get $k)))))
          (local.set $k (i32.add (local.get $k) (i32.const 1)))
          (br_if $bytes (i32.lt_u (local.get $k) (global.get $stride))))
        (call $write (i32.add (local.get $first) (local.get $i)) (i32.const 1) (local.get $line))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br_if $out (i32.lt_u (local.get $i) (local.get $rows))))
      (local.set $first (i32.add (local.get $first) (local.get $rows)))
      (br_if $parts (i32.lt_u (local.get $first) (local.get $end))))))
