(function_declaration name: (identifier) @name) @definition.function
(class_declaration name: (type_identifier) @name) @definition.class
; Getters/setters before generic method — dedup ensures these win
(method_definition "get" name: (property_identifier) @name) @definition.getter
(method_definition "set" name: (property_identifier) @name) @definition.setter
(method_definition name: (property_identifier) @name) @definition.function
(interface_declaration name: (type_identifier) @name) @definition.interface
(type_alias_declaration name: (type_identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.enum
(variable_declarator
  name: (identifier) @name
  value: [(arrow_function) (function_expression)]) @definition.function
; export default function() {}
(export_statement "default" @name (function_expression) @definition.function)
