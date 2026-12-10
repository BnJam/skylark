(function_declaration name: (identifier) @name) @definition.function
(method_declaration name: (field_identifier) @name) @definition.function
; Package-level declarations only; locals inside function bodies are not symbols.
; Specific type patterns first — dedup ensures these win over the catch-all
(source_file (type_declaration (type_spec name: (type_identifier) @name type: (interface_type))) @definition.interface)
(source_file (type_declaration (type_spec name: (type_identifier) @name type: (struct_type))) @definition.struct)
; Catch-all for type aliases, function types, etc. (deduped away for interface/struct)
(source_file (type_declaration (type_spec name: (type_identifier) @name)) @definition.type)
(source_file (const_declaration (const_spec name: (identifier) @name)) @definition.const)
(source_file (var_declaration (var_spec name: (identifier) @name)) @definition.var)
