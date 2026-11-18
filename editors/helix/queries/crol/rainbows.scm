[
  (block)
  (variant_block)
  (variant)
  (list_expr)
  (tuple_expr)
  (arg_list)
  (paren_expr)
] @rainbow.scope

["{" "}" "[" "]" "(" ")"] @rainbow.bracket
; Not the `<` and `>` of a comparison, `(level >= 1)`.
(variant ["<" ">"] @rainbow.bracket)
