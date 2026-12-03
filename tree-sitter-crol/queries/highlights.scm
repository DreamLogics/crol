; Syntax highlighting for CROL.

(line_comment) @comment
(block_comment) @comment

[(string) (raw_string) (char)] @string
[(integer) (float)] @number
["true" "false"] @boolean
(id) @string.special.symbol

; Keys and fields.
(key (identifier) @property)
(key (string) @property)
(field_selector name: (identifier) @property)
(index_selector index: (tuple_index) @property)
(type_step name: (identifier) @property)
(type_step index: (tuple_index) @property)

; Type names, variants and constructors.
(block type: (identifier) @type)
(named_tuple name: (identifier) @constructor)
(macro_call name: (identifier) @function)
(unit_name !parameter (identifier) @constant)
(type_attr name: (identifier) @type)
(use_alias name: (identifier) @type)
(type_expr (identifier) @type)

; References and binds.
[(self) (top) (root) (parent) (default)] @variable.special
(reference "&" @variable.special)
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
["use" "schema" "type" "scope" "extends" "variant" "as" "super" "in"] @keyword

; Operators and punctuation.
["+" "-" "*" "/" "%" "~" "~^" "|" "??" "^" "&" "!" "?" ":=" "=" ".." "..="] @operator
[":" ";" "," "." "::"] @punctuation.delimiter
["{" "}" "[" "]" "(" ")"] @punctuation.bracket
