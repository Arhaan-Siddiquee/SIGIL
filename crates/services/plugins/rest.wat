(module
  ;; Reject nonempty GET and HEAD bodies and cap expanded payloads.
  (func (export "route") (param $action i32) (param $flags i32) (param $bytes i32) (result i32)
    (if (i32.ne (i32.and (local.get $flags) (i32.const 3)) (i32.const 3)) (then (return (i32.const 0))))
    (if (i32.gt_u (i32.sub (local.get $action) (i32.const 1)) (i32.const 6)) (then (return (i32.const 0))))
    (if (i32.gt_u (local.get $bytes) (i32.const 262144)) (then (return (i32.const 0))))
    (if (i32.and (i32.ne (local.get $bytes) (i32.const 0))
        (i32.or (i32.eq (local.get $action) (i32.const 1)) (i32.eq (local.get $action) (i32.const 6))))
        (then (return (i32.const 0))))
    (i32.add (i32.const 200) (local.get $action)))
)
