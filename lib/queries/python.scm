; Decorated function — @decorator capture; @definition.function anchored to inner node
(decorated_definition
  (decorator (identifier) @decorator)
  definition: (function_definition name: (identifier) @name) @definition.function)
; Decorated class
(decorated_definition
  (decorator (identifier) @decorator)
  definition: (class_definition name: (identifier) @name) @definition.class)
; Methods / nested functions inside a class — @scope = enclosing class name
(class_definition
  name: (identifier) @scope
  body: (block
    (function_definition name: (identifier) @name) @definition.function))
; Inner classes inside a class — @scope = enclosing class name
(class_definition
  name: (identifier) @scope
  body: (block
    (class_definition name: (identifier) @name) @definition.class))
; Plain function (also catches async def — same node type in tree-sitter Python)
(function_definition name: (identifier) @name) @definition.function
; Plain class
(class_definition name: (identifier) @name) @definition.class
