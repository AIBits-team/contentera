(component
  (type $kind (enum "item-hook" "field-validator" "endpoint" "capability-provider"))
  (export $extension "extension" (type $kind))
  (core module $guest
    (memory (export "memory") 2)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) i32.const 1024)
    (func (export "invoke") (param i32 i32 i32) (result i32)
      ;; Copy the input pointer and length into the canonical ABI return area.
      i32.const 0 local.get 1 i32.store
      i32.const 4 local.get 2 i32.store
      i32.const 0))
  (core instance $g (instantiate $guest))
  (func (export "invoke") (param "kind" $extension) (param "input" string) (result string)
    (canon lift (core func $g "invoke") (memory (core memory $g "memory")) (realloc (core func $g "realloc")))))
