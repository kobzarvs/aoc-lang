; Comments
(comment) @comment.line

; Strings and template placeholders
(string) @string
(escape_sequence) @constant.character.escape
(escaped_brace) @constant.character.escape
(template_placeholder) @variable.parameter

; Numbers
(float) @constant.numeric.float
(integer) @constant.numeric.integer

; Constants and builtins
(boolean) @constant.builtin.boolean
(null) @constant.builtin
(direction_constant) @constant.builtin
(axis_constant) @constant.builtin
(topic) @variable.builtin

; Keywords
(section_keyword) @keyword.storage.type
(fn_keyword) @keyword.function
(control_keyword) @keyword.control
(logical_keyword) @keyword.operator

; General identifiers (placed before more specific captures)
(identifier) @variable
(mut_identifier) @function

; ALL_CAPS constants and PascalCase types
((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))

((identifier) @type
  (#match? @type "^[A-Z][A-Za-z0-9_]*$"))

((identifier) @type.builtin
  (#match? @type.builtin "^(Grid|RectIndex|Rectangle|Rect|Box|Segment|Ray|Line|Circle|Sphere)$"))

; Functions, methods, fields, lambda parameters, pipe targets
(field_access
  field: (identifier) @variable.other.member)

(function_definition
  name: (identifier) @function)

(call_expression
  function: (identifier) @function)

(call_expression
  function: (mut_identifier) @function)

(method_call
  method: (identifier) @function.method)

(method_call
  method: (mut_identifier) @function.method)

(pipe_call
  function: (identifier) @function)

(pipe_call
  function: (mut_identifier) @function)

; Keep builtin types highlighted as types even after `|>` or in constructor calls
(pipe_call
  function: ((identifier) @type.builtin
    (#match? @type.builtin "^(Grid|RectIndex|Rectangle|Rect|Box|Segment|Ray|Line|Circle|Sphere)$")))

(call_expression
  function: ((identifier) @type.builtin
    (#match? @type.builtin "^(Grid|RectIndex|Rectangle|Rect|Box|Segment|Ray|Line|Circle|Sphere)$")))

(lambda_param
  param: (identifier) @variable.parameter)

; Operators and punctuation
(pipe_operator) @operator
(fat_arrow) @operator
(range_operator) @operator
(operator) @operator

(punctuation) @punctuation.delimiter
["(" ")" "[" "]" "{" "}"] @punctuation.bracket
[":" "."] @punctuation.delimiter
