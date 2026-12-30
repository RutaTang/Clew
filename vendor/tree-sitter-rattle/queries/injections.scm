; A clause's text is AnTT. Install tree-sitter-antt from antt/editors/tree-sitter in the Rattle
; repository, which reads a lone term as it appears in a clause.
((antt) @injection.content
 (#set! injection.language "antt")
 (#set! injection.include-children))

; Macro bodies are Rattle, as in tree-sitter-rust.
((macro_invocation
  (token_tree) @injection.content)
 (#set! injection.language "rattle")
 (#set! injection.include-children))

((macro_rule
  (token_tree) @injection.content)
 (#set! injection.language "rattle")
 (#set! injection.include-children))
