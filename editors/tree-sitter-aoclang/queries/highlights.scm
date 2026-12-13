; Comments, directives, attributes
(comment) @comment.line
((directive) @keyword.directive
  (#match? @keyword.directive "^#[ \\t]*([dD][eE][fF][iI][nN][eE]|[iI][fF]([nN]?[dD][eE][fF])?|[eE][lL][sS][eE]|[eE][nN][dD][iI][fF]|[uU][nN][dD][eE][fF])$"))
(attribute) @attribute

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

; Contextual and Core keywords (placed before field_access / method_call so `.type` / `.use` stay members)
((identifier) @keyword.control.import
  (#match? @keyword.control.import "^(use|import)$"))

((identifier) @keyword.storage.type
  (#match? @keyword.storage.type "^(struct|enum|union|bitfield|impl|type|let)$"))

((identifier) @keyword.storage.modifier
  (#match? @keyword.storage.modifier "^(pub|mut|unsafe|extern|async)$"))

((identifier) @keyword.control
  (#match? @keyword.control "^(when|await|test)$"))

((identifier) @keyword.operator
  (#match? @keyword.operator "^as$"))

; PascalCase types, ALL_CAPS constants, builtin constants and primitive/builtin types
((identifier) @type
  (#match? @type "^[A-Z][A-Za-z0-9_]*$"))

((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))

((identifier) @constant.builtin
  (#match? @constant.builtin "^(Ok|Err)$"))

((identifier) @type.builtin
  (#match? @type.builtin "^(int|float|bool|char|str|i8|i16|i32|i64|i128|isize|u8|u16|u32|u64|u128|usize|f32|f64|Bytes|Bits|Result|List|Dict|Set|Opt|Grid|RectIndex|Rectangle|Rect|Box|Segment|Ray|Line|Circle|Sphere|VisScene)$"))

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

; Keep builtin types and Result constructors highlighted as types/constants in calls and after `|>`
(pipe_call
  function: ((identifier) @type.builtin
    (#match? @type.builtin "^(Bytes|Bits|Result|List|Dict|Set|Opt|Grid|RectIndex|Rectangle|Rect|Box|Segment|Ray|Line|Circle|Sphere|VisScene)$")))

(call_expression
  function: ((identifier) @type.builtin
    (#match? @type.builtin "^(Bytes|Bits|Result|List|Dict|Set|Opt|Grid|RectIndex|Rectangle|Rect|Box|Segment|Ray|Line|Circle|Sphere|VisScene)$")))

(call_expression
  function: ((identifier) @constant.builtin
    (#match? @constant.builtin "^(Ok|Err)$")))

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
