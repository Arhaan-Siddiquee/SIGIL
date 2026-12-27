(module
  ;; Flags 4 and 8 select Python and Go, respectively. Require an individual target for action 3.
  (func (export "route") (param $action i32) (param $flags i32) (param $bytes i32) (result i32)
    (if (i32.ne (i32.and (local.get $flags) (i32.const 3)) (i32.const 3)) (then (return (i32.const 0))))
    (if (i32.gt_u (i32.sub (local.get $action) (i32.const 1)) (i32.const 2)) (then (return (i32.const 0))))
    (if (i32.gt_u (local.get $bytes) (i32.const 1024)) (then (return (i32.const 0))))
    (if (i32.and (i32.eq (local.get $action) (i32.const 3)) (i32.eqz (local.get $bytes))) (then (return (i32.const 0))))
    (i32.add (local.get $action)
      (i32.add (i32.const 300) (i32.mul (i32.const 10) (i32.shr_u (i32.and (local.get $flags) (i32.const 12)) (i32.const 2))))))
)
