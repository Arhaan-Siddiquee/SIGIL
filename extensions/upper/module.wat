(module
  (func (export "map_scalar") (param $c i32) (result i32)
    (if (result i32)
        (i32.lt_u (i32.sub (local.get $c) (i32.const 97)) (i32.const 26))
        (then (i32.sub (local.get $c) (i32.const 32)))
        (else (local.get $c)))))
