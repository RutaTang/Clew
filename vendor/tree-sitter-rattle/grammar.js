/**
 * @file Rattle grammar for tree-sitter
 * @license Apache-2.0
 *
 * Rattle (https://github.com/anthropics/rattle) is a Rust-like language whose contracts and proofs are
 * written in AnTT. This grammar extends tree-sitter-rust (MIT, see rust/LICENSE) with what Rattle adds:
 *
 * - contract clauses after a signature: `requires { .. }`, `ensures name { .. }`, `requires* { .. }`,
 *   `ensures io { .. }`, `always io { .. }`, `total_if`, `panics_only_if`, `canceled`, `spec`, `borrowed`,
 *   and an `asm fn`'s `for "x86-64-v3" { .. }`
 * - ghost code: `ghost { from .. use .. };`, `ghost limit: { ℕ }` parameters, `ghost even: { .. }` fields,
 *   and `ghost Value = { .. };` / `ghost value: { .. } = { .. };` members of traits and impls
 * - `prove! { .. }`
 * - levels: `<level l>` parameters, `fn<m>(u8)` and `Fn<0>(T)`, and `logic l` on impls and traits
 * - `&pin mut T`, `&pin const T`, `pin` fields, parameters, `pin self` and `let pin mut`
 * - `asm fn`, `safe fn`, `final fn`, named impls (`impl Ord for Point as ByX`), `derive()` macro rules
 *
 * The text in a clause's braces is AnTT. It is kept as one `antt` node, which queries/injections.scm hands
 * to tree-sitter-antt (antt/editors/tree-sitter in the Rattle repository).
 */

/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

import rust from './rust/grammar.js';

const CLAUSE_WORDS = ['requires', 'ensures', 'total_if', 'panics_only_if', 'canceled', 'spec', 'borrowed', 'always'];

const primitiveTypes = [
  'u8', 'i8', 'u16', 'i16', 'u32', 'i32', 'u64', 'i64', 'u128', 'i128', 'isize', 'usize', 'f32', 'f64',
  'bool', 'str', 'char',
];

export default grammar(rust, {
  name: 'rattle',

  rules: {
    // A clause's body: balanced braces around AnTT text. AnTT's strings and `--` comments are not read
    // here, so a brace inside one is still counted.
    antt_block: $ => seq('{', optional($.antt), '}'),
    antt: $ => repeat1(choice($._antt_text, $._antt_group)),
    _antt_group: $ => seq('{', repeat(choice($._antt_text, $._antt_group)), '}'),
    _antt_text: _ => token(prec(-1, /[^{}\s]+/)),

    contract_clause: $ => seq(
      field('kind', alias(choice(...CLAUSE_WORDS), $.clause_keyword)),
      optional(field('raw', alias(token.immediate('*'), $.raw_marker))),
      optional(field('name', alias($.identifier, $.clause_name))),
      field('body', $.antt_block),
    ),

    // ghost limit: { ℕ }
    ghost_parameter: $ => seq(
      'ghost',
      field('name', $.identifier),
      ':',
      field('type', $.antt_block),
    ),

    // asm fn f(..) .. for "x86-64-v3" { machine_code [ .. ] } { reference body }
    assembly_clause: $ => seq(
      'for',
      field('processor', $.string_literal),
      field('code', $.antt_block),
    ),

    _contract: $ => repeat1(choice($.contract_clause, $.ghost_parameter, $.assembly_clause, $.logic_clause)),

    _closure_contract: $ => repeat1(choice($.contract_clause, $.ghost_parameter)),

    // `asm` and `safe` are ordinary names unless `fn` follows.
    asm_fn: _ => token(prec(1, /asm\s+fn/)),
    safe_fn: _ => token(prec(1, /safe\s+fn/)),
    _fn: $ => choice('fn', $.asm_fn, $.safe_fn),

    function_item: $ => seq(
      optional($.visibility_modifier),
      optional($.function_modifiers),
      $._fn,
      field('name', choice($.identifier, $.metavariable)),
      field('type_parameters', optional($.type_parameters)),
      field('parameters', $.parameters),
      optional(seq('->', field('return_type', $._type))),
      optional($.where_clause),
      optional(field('contract', alias($._contract, $.contract))),
      field('body', $.block),
    ),

    function_signature_item: $ => seq(
      optional($.visibility_modifier),
      optional($.function_modifiers),
      $._fn,
      field('name', choice($.identifier, $.metavariable)),
      field('type_parameters', optional($.type_parameters)),
      field('parameters', $.parameters),
      optional(seq('->', field('return_type', $._type))),
      optional($.where_clause),
      optional(field('contract', alias($._contract, $.contract))),
      ';',
    ),

    function_modifiers: $ => repeat1(choice(
      'async',
      'default',
      'const',
      'unsafe',
      'final',
      $.extern_modifier,
    )),

    closure_expression: $ => prec(-1, seq(
      optional('static'),
      optional('async'),
      optional('move'),
      field('parameters', $.closure_parameters),
      choice(
        seq(
          optional(seq('->', field('return_type', $._type))),
          optional(field('contract', alias($._closure_contract, $.contract))),
          field('body', $.block),
        ),
        field('body', choice($._expression, '_')),
      ),
    )),

    // ghost { from std.List use map };
    ghost_import: $ => prec.right(seq('ghost', field('body', $.antt_block), optional(';'))),

    // ghost Value = { ℕ };   ghost value: { Self → ℕ };   ghost value: { Self → ℕ } = { λ _. 0 };
    ghost_item: $ => prec.right(seq(
      optional($.visibility_modifier),
      'ghost',
      field('name', $.identifier),
      choice(
        seq(':', field('type', $.antt_block), optional(seq('=', field('value', $.antt_block)))),
        seq('=', field('value', $.antt_block)),
      ),
      optional(';'),
    )),

    _declaration_statement: ($, original) => choice(
      original,
      $.ghost_import,
      $.ghost_item,
    ),

    // prove! { left + right < 256 };   A function named `prove` is still a call.
    prove_expression: $ => seq(
      alias(token(prec(1, 'prove!')), $.prove_keyword),
      field('body', $.antt_block),
    ),

    _expression_except_range: ($, original) => choice(
      original,
      $.prove_expression,
    ),

    // A ghost field states an invariant: `ghost even: { n % 2 ≡ 0 }`. A `pin` field is pinned with its value.
    field_declaration: $ => choice(
      seq(
        optional($.visibility_modifier),
        optional($.pin_specifier),
        field('name', $._field_identifier),
        ':',
        field('type', $._type),
      ),
      seq(
        optional($.visibility_modifier),
        'ghost',
        field('name', $._field_identifier),
        ':',
        field('invariant', $.antt_block),
      ),
    ),

    ordered_field_declaration_list: $ => seq(
      '(',
      sepBy(',', seq(
        repeat($.attribute_item),
        optional($.visibility_modifier),
        optional($.pin_specifier),
        field('type', $._type),
      )),
      optional(','),
      ')',
    ),

    // struct Simd<T, const N: usize> where LaneCount<N>: SupportedLaneCount;
    struct_item: $ => seq(
      optional($.visibility_modifier),
      'struct',
      field('name', $._type_identifier),
      field('type_parameters', optional($.type_parameters)),
      choice(
        seq(
          optional($._logic_and_where),
          field('body', $.field_declaration_list),
        ),
        seq(
          field('body', $.ordered_field_declaration_list),
          optional($._logic_and_where),
          ';',
        ),
        seq(optional($._logic_and_where), ';'),
      ),
    ),

    // pub type Held;   in an extern block
    associated_type: $ => seq(
      optional($.visibility_modifier),
      'type',
      field('name', $._type_identifier),
      field('type_parameters', optional($.type_parameters)),
      field('bounds', optional($.trait_bounds)),
      optional($.where_clause),
      ';',
    ),

    pin_specifier: _ => 'pin',

    // &pin mut T, &pin const T
    reference_type: $ => seq(
      '&',
      optional($.lifetime),
      optional(choice(
        $.mutable_specifier,
        seq($.pin_specifier, choice($.mutable_specifier, 'const')),
      )),
      field('type', $._type),
    ),

    reference_expression: $ => prec(12, seq(
      '&',
      choice(
        seq('raw', choice('const', $.mutable_specifier)),
        seq($.pin_specifier, choice($.mutable_specifier, 'const')),
        optional($.mutable_specifier),
      ),
      field('value', $._expression),
    )),

    self_parameter: $ => seq(
      optional($.pin_specifier),
      optional('&'),
      optional($.lifetime),
      optional(choice(
        $.mutable_specifier,
        seq($.pin_specifier, choice($.mutable_specifier, 'const')),
      )),
      $.self,
    ),

    parameter: $ => seq(
      optional($.pin_specifier),
      optional($.mutable_specifier),
      field('pattern', choice(
        $._pattern,
        $.self,
      )),
      ':',
      field('type', $._type),
    ),

    let_declaration: $ => seq(
      'let',
      optional($.pin_specifier),
      optional($.mutable_specifier),
      field('pattern', $._pattern),
      optional(seq(
        ':',
        field('type', $._type),
      )),
      optional(seq(
        '=',
        field('value', $._expression),
      )),
      optional(seq(
        'else',
        field('alternative', $.block),
      )),
      ';',
    ),

    // <'a, level l, T>
    level_parameter: $ => seq('level', field('name', $.identifier)),

    type_parameters: $ => prec(1, seq(
      '<',
      sepBy1(',', seq(
        repeat($.attribute_item),
        choice(
          $.metavariable,
          $.type_parameter,
          $.lifetime_parameter,
          $.const_parameter,
          $.level_parameter,
        ),
      )),
      optional(','),
      '>',
    )),

    // fn<m>(u8) -> u8, Fn<0>(T) -> Term
    function_type: $ => seq(
      optional($.for_lifetimes),
      prec(15, seq(
        choice(
          seq(
            field('trait', choice(
              $._type_identifier,
              $.scoped_type_identifier,
            )),
            optional(field('levels', $.type_arguments)),
          ),
          seq(
            optional($.function_modifiers),
            'fn',
            optional(field('levels', $.type_arguments)),
          ),
        ),
        field('parameters', $.parameters),
      )),
      optional(seq('->', field('return_type', $._type))),
    ),

    // where l >= 1, l >= m + 1
    level_bound: $ => seq(
      field('level', $.identifier),
      field('operator', choice('>=', '>', '==', '<', '<=')),
      field('bound', choice($.identifier, $.integer_literal, $.level_sum, seq('{', $.level_sum, '}'))),
    ),
    level_sum: $ => seq($.identifier, '+', $.integer_literal),

    where_clause: $ => prec.right(seq(
      'where',
      optional(seq(
        sepBy1(',', choice($.where_predicate, $.level_bound)),
        optional(','),
      )),
    )),

    // where fn(u32) -> u32: Unconditional
    where_predicate: $ => seq(
      field('left', choice(
        $.lifetime,
        $._type_identifier,
        $.scoped_type_identifier,
        $.generic_type,
        $.reference_type,
        $.pointer_type,
        $.tuple_type,
        $.unit_type,
        $.array_type,
        $.function_type,
        $.higher_ranked_trait_bound,
        alias(choice(...primitiveTypes), $.primitive_type),
      )),
      field('bounds', $.trait_bounds),
    ),

    // impl Ord for Point as ByX { .. }   unsafe impl<level l, T> Owns for Snapshot<T> logic l { .. }
    impl_item: $ => seq(
      optional($.visibility_modifier),
      optional('unsafe'),
      'impl',
      field('type_parameters', optional($.type_parameters)),
      optional(seq(
        optional('!'),
        field('trait', choice(
          $._type_identifier,
          $.scoped_type_identifier,
          $.generic_type,
        )),
        'for',
      )),
      field('type', $._type),
      optional(seq('as', field('impl_name', $._type_identifier))),
      optional($._logic_and_where),
      choice(field('body', $.declaration_list), ';'),
    ),

    trait_item: $ => seq(
      optional($.visibility_modifier),
      optional('unsafe'),
      'trait',
      field('name', $._type_identifier),
      field('type_parameters', optional($.type_parameters)),
      field('bounds', optional($.trait_bounds)),
      optional($._logic_and_where),
      field('body', $.declaration_list),
    ),

    logic_clause: $ => seq('logic', field('level', $.identifier)),
    _logic_and_where: $ => choice(
      seq($.logic_clause, optional($.where_clause)),
      seq($.where_clause, optional($.logic_clause)),
    ),

    // derive() ($item:item) => { .. };
    macro_rule: $ => seq(
      optional(seq(alias('derive', $.identifier), field('derive', $.token_tree_pattern))),
      field('left', $.token_tree_pattern),
      '=>',
      field('right', $.token_tree),
    ),

    // do { .. } finally { .. }
    do_expression: $ => seq('do', field('body', $.block), optional(seq('finally', field('finally', $.block)))),

    // async move requires { .. } ensures { .. } { .. }
    async_block: $ => seq(
      'async',
      optional('move'),
      optional(field('contract', alias($._closure_contract, $.contract))),
      $.block,
    ),

    _expression_ending_with_block: ($, original) => choice(original, $.do_expression),

    // ref pin const again, pin mut x
    pin_pattern: $ => prec(-1, seq(
      $.pin_specifier,
      choice($.mutable_specifier, 'const'),
      $.identifier,
    )),

    _pattern: ($, original) => choice(original, $.pin_pattern),

    // offset::<-128>()
    type_arguments: $ => seq(
      token(prec(1, '<')),
      sepBy1(',', seq(
        choice(
          $._type,
          $.type_binding,
          $.lifetime,
          $._literal,
          $.negative_literal,
          $.block,
        ),
        optional($.trait_bounds),
      )),
      optional(','),
      '>',
    ),

    // Macros may carry clauses, so their token trees take AnTT's symbols, such as ≡ and →.
    _non_special_token: ($, original) => choice(
      original,
      alias(token(prec(-1, /[^\x00-\x7F]/)), $.symbol),
      'ghost', 'requires', 'ensures', 'final', 'do', 'dyn',
    ),
  },
});

function sepBy1(sep, rule) {
  return seq(rule, repeat(seq(sep, rule)));
}

function sepBy(sep, rule) {
  return optional(sepBy1(sep, rule));
}
