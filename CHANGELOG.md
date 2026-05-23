
# Change Log
all notable changes to this project will be documented in this file.
 
the format is based on [Keep a Changelog](http://keepachangelog.com/)
and this project adheres to [Semantic Versioning](http://semver.org/).

## [Unreleased]

### Added
- **Hindley-Milner type inference** with row types, run between parse and
  eval. Programs are type-checked before any code runs; type-correct
  programs behave exactly as before.
  - Surfaces:
    - REPL `#show EXPR` (alias `#s EXPR`) prints the inferred type. The
      REPL maintains a persistent type env across the session, so
      `#s f` works after `f = ...`.
    - `ff --check FILE` parses and type-checks a file without running it,
      printing the inferred program type or a type error.
    - `eval_file` / `eval_source` now type-check before evaluation; type
      errors abort with a clear message.
  - Inferred shape: `Number`, `String`, `Char`, `Bool`, `Unit`, `Pid`,
    `Range`, `List a`, `Set a`, `a -> b`, structural records
    `{name: T, ... | r}`, polymorphic atom variants `[| :ok, :err | r |]`,
    `let`-polymorphism with proper generalization (recursive bindings work).
  - **Module registry**: built-in modules have closed-row schemes with
    per-member polymorphism. `String.upper`, `String.len`, `List.head`,
    `List.concat`, `Object.get`, `Json.parse`, `Http.get`, `Io.stdout`,
    `Fs.open`, `Env.var`, `Actor.spawn`, etc. all have honest types and
    catch mis-typed arguments (`String.upper(42)` is a type error;
    `List.concat([1,2], ["a","b"])` is a type error). Modules accessed
    via `import "X"` use the registry too when `X` is a known name.
  - Type-checker is permissive on constructs the static system can't
    precisely model (unknown identifiers, non-atom-keyed objects, lazy
    cons spines): these decay to fresh type variables rather than hard
    errors, so existing programs continue to type-check.
- `String.from_chars(seq)`
  - inverse of `String.chars`: realizes a sequence of chars (and/or string
    fragments) into a real `String`. Accepts a `List`, a `Cons` spine
    (including the char-cons-with-String-tail form built by `'a' :: 'b' ::
    ""`), or a real `String` (idempotent). The escape hatch for cons-built
    "strings" that need to flow into other native `String.*` functions, which
    reject lazy `Cons` values.
- `List.force(list_or_cons)`
  - forces a list or cons spine into a list
- `Char` value type — a single UTF-8 codepoint, written with single quotes:
  `'a'`, `'漢'`, `'\n'`. A string is conceptually a list of chars; cons-peeling
  a string now yields a `Char` head (e.g. `h :: t = "abc"` binds `h = 'a'`,
  `t = "bc"`). `String.chars` returns a list of `Char`. `typeof('a') == :char`.
  Char ↔ string cons composes a string: `'a' :: "bc"`, `"ab" :: 'c'`, and
  `'a' :: 'b'` all yield strings; `'a' :: ['b', 'c']` yields a list.
- `each(f, xs)` — calls `f` on each element in `xs`
- REPL `#repeat` (alias `#.`) reevaluates the last command

### Changed
- **BREAKING** Removed arbitrary rational `Number` type in favour of `Float` and `Int` types. They are both limited to 64 bits.
- **BREAKING** `List` module now accepts any sequence (List, Cons-spine, Set, Object, String)
- **BREAKING** cons-peeling a string in a pattern binds the head as a `Char`
  rather than a 1-char `String` (e.g. `h :: _ = "hello"` now gives `h = 'h'`).
  `String.chars` likewise returns chars now.
- Every `stdlib` module is available in global namespace by default.
- Grammar cleanup: the built-in arithmetic, comparison, and substring-match
  operators no longer have dedicated parser tokens — they're recognized by the
  same `custom_op_*` buckets that handle user-defined operators, and routed
  through the existing `(OP)(a)(b)` desugar. `==`/`!=` keep their old precedence
  (one level looser than `<`/`<=`/`>`/`>=`/`~`/`!~`), so `a == b < c` still
  parses as `a == (b < c)`. User-defined ops starting with `=` (e.g. `==>`) go
  in the equality bucket; those starting with `<`, `>`, `~`, `$`, or `!` (other
  than `!=`-prefixed) go in the relational bucket.
- **BREAKING** function application operators `<<` and `>>` have been changed to `@<` and `@>` respectively.
- **BREAKING** Io module is now available in the global namespace as `Io` instead of `IO`

## [0.1.6] - 2025-05-21

### Added
- String escape sequences:
  - `\n`, `\t`, `\r`, `\0`, `\\`
- `String.format(template, args)`
  Rust-`format!`-style interpolation. `{}` consumes the next arg, `{N}` picks by
  index, `{:?}` / `{N:?}` quote strings (and otherwise match the default value
  display). `{{` and `}}` are literal braces. Args are a list (or any
  cons-spine), so `args |> String.format("...")` composes naturally.

### Changed
- **BREAKING** Built-in infix operators (`+`, `-`, `*`, `/`, `%`, `**`, `==`,
  `!=`, `<`, `<=`, `>`, `>=`, `~`, `!~`) are now ordinary variables bound in
  the prelude — same model as user-defined operators. `1 + 2` desugars to
  `(+)(1)(2)`, so you can write `inc = (+)(1)`, `plus = (+)`, or shadow them
  with `(+) = (a, b) => ...`. `&&`, `||`, and `::` keep their special AST
  forms because they have non-strict semantics regular functions can't
  reproduce.
- **BREAKING** `+` is number-only. String concatenation lives on `::`
  (which already supported it), e.g. `"foo" :: "bar"` → `"foobar"`.
- **BREAKING** `^` removed as a power-operator alias. Use `**`.

### Fixed
- Dot access now binds tighter than juxtaposition, so `map String.trim` parses
  as `map(String.trim)` instead of `(map String).trim`. Lets module members
  flow through `|>` without parens: `xs |> map String.trim`.


## [0.1.5] - 2025-05-21

improvements to stdlib `String` module

### Added
- `String.split_at(i, s)`
  splits the string `s` at position `i` and returns the pair.
  if `i` is oob, returns `[s, ""]`

 
## [0.1.4] - 2025-05-21
 
improvements to prelude/ stdlib
 
### Added
- `take_while`
  accepts a predicate and a consable
 
### Changed
- **BREAKING** `IO.stdin().lines()` includes line sep (`\n`, `\r\n`)
  behaviour matches rust's `std::io::BufReader::lines`
 
### Fixed
