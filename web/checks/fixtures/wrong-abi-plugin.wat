;; Deliberately wrong plugin ABI version (2 instead of 1).
(module
  (memory (export "memory") 1)
  (func (export "terrane_abi_version") (result i32)
    i32.const 2)
  (func (export "terrane_apply")
    (param i32 i32 i64 f32 f32 f32 f32)
    (result i32)
    i32.const 0))
