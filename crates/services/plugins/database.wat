(module
  ;; 4 selects the external driver, 8 requires a typed write confirmation.
  (func (export "route") (param $action i32) (param $flags i32) (param $bytes i32) (result i32)
    (if (i32.ne (i32.and (local.get $flags) (i32.const 3)) (i32.const 3)) (then (return (i32.const 0))))
    (if (i32.gt_u (i32.sub (local.get $action) (i32.const 1)) (i32.const 2)) (then (return (i32.const 0))))
    (if (i32.gt_u (local.get $bytes) (i32.const 65536)) (then (return (i32.const 0))))
    (if (i32.and (i32.eq (local.get $action) (i32.const 3))
        (i32.eqz (i32.and (local.get $flags) (i32.const 8)))) (then (return (i32.const 0))))
    (i32.add (local.get $action)
        (select (i32.const 110) (i32.const 100) (i32.and (local.get $flags) (i32.const 4)))))
)
