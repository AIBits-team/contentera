(component
  (type $kind (enum "item-hook" "field-validator" "endpoint" "capability-provider"))
  (export $extension "extension" (type $kind))
  (import "caller-id" (func $caller (result string)))
  (core module $memory
    (memory (export "memory") 2)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) i32.const 1024))
  (core instance $g (instantiate $memory))
  (core func $lower (canon lower (func $caller)
    (memory (core memory $g "memory")) (realloc (core func $g "realloc"))))
  (core module $guest
    (import "host" "caller" (func $id (param i32)))
    (func (export "call") (param i32 i32 i32) (result i32)
      i32.const 0 call $id i32.const 0))
  (core instance $wrapper (instantiate $guest (with "host" (instance (export "caller" (func $lower))))))
  (func (export "invoke") (param "kind" $extension) (param "input" string) (result string)
    (canon lift (core func $wrapper "call") (memory (core memory $g "memory"))
      (realloc (core func $g "realloc")))))
