/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

module.exports = grammar({
  name: "aoclang",

  word: ($) => $.identifier,

  extras: ($) => [/[ \t\r\n]+/, $.comment],

  rules: {
    source_file: ($) => repeat($._item),

    _item: ($) =>
      choice(
        $.section_header,
        $.function_definition,
        $.do_block,
        $.method_call,
        $.field_access,
        $.call_expression,
        $.lambda_param,
        $.pipe_call,
        $.parenthesized,
        $.bracketed,
        $.braced,
        $.string,
        $.float,
        $.integer,
        $.boolean,
        $.null,
        $.topic,
        $.direction_constant,
        $.axis_constant,
        $.control_keyword,
        $.logical_keyword,
        $.section_keyword,
        $.fn_keyword,
        $.pipe_operator,
        $.fat_arrow,
        $.range_operator,
        $.operator,
        $.punctuation,
        $.mut_identifier,
        $.identifier
      ),

    comment: (_) => token(seq("//", /[^\n]*/)),

    section_header: ($) =>
      prec(
        4,
        seq(
          field("name", $.section_keyword),
          ":"
        )
      ),

    function_definition: ($) =>
      prec(
        4,
        seq(
          $.fn_keyword,
          field("name", $.identifier)
        )
      ),

    do_block: ($) =>
      prec(
        4,
        seq(
          field("keyword", alias("do", $.control_keyword)),
          "{",
          repeat($._item),
          "}"
        )
      ),

    method_call: ($) =>
      prec(
        3,
        seq(
          ".",
          field("method", choice($.mut_identifier, $.identifier)),
          field("arguments", $.arguments)
        )
      ),

    field_access: ($) =>
      prec(
        1,
        seq(
          ".",
          field("field", $.identifier)
        )
      ),

    call_expression: ($) =>
      prec(
        2,
        seq(
          field("function", choice($.mut_identifier, $.identifier)),
          field("arguments", $.arguments)
        )
      ),

    arguments: ($) => seq("(", repeat($._item), ")"),

    lambda_param: ($) =>
      prec(
        3,
        seq(
          field("param", $.identifier),
          $.fat_arrow
        )
      ),

    pipe_call: ($) =>
      prec(
        2,
        seq(
          field("operator", $.pipe_operator),
          field("function", choice($.mut_identifier, $.identifier))
        )
      ),

    parenthesized: ($) => seq("(", repeat($._item), ")"),
    bracketed: ($) => seq("[", repeat($._item), "]"),
    braced: ($) => seq("{", repeat($._item), "}"),

    string: ($) => choice($.double_quoted_string, $.single_quoted_string),

    double_quoted_string: ($) =>
      seq(
        '"',
        repeat(
          choice(
            $.escape_sequence,
            $.escaped_brace,
            $.template_placeholder,
            /[^"\\{\n]+/,
            "{"
          )
        ),
        '"'
      ),

    single_quoted_string: ($) =>
      seq(
        "'",
        repeat(
          choice(
            $.escape_sequence,
            $.escaped_brace,
            $.template_placeholder,
            /[^'\\{\n]+/,
            "{"
          )
        ),
        "'"
      ),

    escape_sequence: (_) => token.immediate(seq("\\", /./)),
    escaped_brace: (_) => token.immediate(choice("{{", "}}")),
    template_placeholder: (_) =>
      token.immediate(
        seq(
          "{",
          choice("int", "uint", "float", "ident", "word", "char", "rest", "ws", "_"),
          "}"
        )
      ),

    float: (_) =>
      token(
        choice(
          /\d[\d_]*\.\d[\d_]*([eE][+-]?\d[\d_]*)?/,
          /\d[\d_]*[eE][+-]?\d[\d_]*/
        )
      ),

    integer: (_) => token(/\d[\d_]*/),

    boolean: (_) => choice("true", "false"),
    null: (_) => "null",
    topic: (_) => "it",

    direction_constant: (_) =>
      choice(
        "NORTH",
        "EAST",
        "SOUTH",
        "WEST",
        "DIRS4",
        "DIRS8",
        "LEFT",
        "RIGHT",
        "FORWARD",
        "BACK"
      ),

    axis_constant: (_) => choice("X", "Y", "Z"),

    control_keyword: (_) =>
      choice(
        "if",
        "elif",
        "else",
        "match",
        "case",
        "while",
        "for",
        "return",
        "break",
        "continue",
        "pass",
        "assert"
      ),

    logical_keyword: (_) => choice("in", "and", "or", "not"),
    section_keyword: (_) => choice("const", "common", "part1", "part2"),
    fn_keyword: (_) => "fn",

    pipe_operator: (_) => choice("|?>>", "|?>", "|>>", "|>"),
    fat_arrow: (_) => "=>",
    range_operator: (_) => choice("..=", ".."),

    operator: (_) =>
      choice(
        "??",
        "++",
        "--",
        "**",
        "==",
        "!=",
        "<=",
        ">=",
        "+=",
        "-=",
        "*=",
        "/=",
        "%=",
        "<<",
        ">>",
        "+",
        "-",
        "*",
        "/",
        "%",
        "<",
        ">",
        "=",
        "&",
        "|",
        "^",
        "!"
      ),

    punctuation: (_) => choice(",", ";", ":", "."),

    mut_identifier: (_) => token(/[a-z_][A-Za-z0-9_]*!/),
    identifier: (_) => /[A-Za-z_][A-Za-z0-9_]*/,
  },
});
