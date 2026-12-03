; Syntax highlighting for CROL, with the scopes of Helix. Where several patterns
; match a node, the last one counts, so the general ones come first.

; Operators and punctuation.
["+" "-" "*" "/" "%" "~" "~^" "|" "??" "^" "&" "!" "?" ":=" "=" ".." "..="] @operator
[":" ";" "," "." "::"] @punctuation.delimiter
["{" "}" "[" "]" "(" ")"] @punctuation.bracket
["use" "schema" "type" "scope" "extends" "variant" "as" "super" "in"] @keyword

; Comments.
(line_comment) @comment.line
((line_comment) @comment.line.documentation
  (#match? @comment.line.documentation "^///"))
(block_comment) @comment.block

; Literals.
[(string) (raw_string)] @string
(char) @constant.character
(integer) @constant.numeric.integer
(float) @constant.numeric.float
["true" "false"] @constant.builtin.boolean
(id) @string.special.symbol

; Keys and fields.
(key (identifier) @variable.other.member)
(key (string) @variable.other.member)
(field_selector name: (identifier) @variable.other.member)
(index_selector index: (tuple_index) @variable.other.member)
(type_step name: (identifier) @variable.other.member)
(type_step index: (tuple_index) @variable.other.member)

; Type names, variants and constructors.
(block type: (identifier) @type)
(named_tuple name: (identifier) @constructor)
(macro_call name: (identifier) @function.macro)
(unit_name !parameter (identifier) @type.enum.variant)
(type_attr name: (identifier) @type)
(use_alias name: (identifier) @type)
(type_expr (identifier) @type)

; References and binds.
[(self) (top) (root) (parent) (default)] @variable.builtin
(reference "&" @variable.builtin)
(bind_name) @variable
(bind name: (identifier) @variable)
(value_bind name: (identifier) @variable)

; Constants: `$name`.
(constant "$" @constant)
(constant name: (identifier) @constant)

; Resolvables: `\level in 0..3, elite -> value`, and their parameters in
; comparisons, `<(level >= 1)>`.
(resolvable ["\\" "->"] @operator)
(param name: (identifier) @variable.parameter)
(unit_name parameter: (identifier) @variable.parameter)
(cond_compare op: _ @operator)

; Variants.
(cond_name (identifier) @label)
(variant ["<" ">"] @punctuation.special)

; Attributes.
(attribute ["#" "!"] @punctuation.special)
(entry_attr "#" @punctuation.special)
(scope_attr "#" @punctuation.special)
