(identifier) @name
(shorthand_property_identifier) @name
(shorthand_property_identifier_pattern) @name
(comment) @comment
(hash_bang_line) @comment
[(string) (template_string) (regex)] @string
(template_substitution) @plain
[(number) (true) (false) (null) (undefined)] @number
[(this) (super)] @keyword

(member_expression object: (identifier) @owner)
(new_expression constructor: (identifier) @type)
(class_declaration name: (_) @type)
(class name: (_) @type)

(function_declaration name: (identifier) @function)
(generator_function_declaration name: (identifier) @function)
(function_expression name: (identifier) @function)
(method_definition name: [(property_identifier) (private_property_identifier)] @function)
(variable_declarator name: (identifier) @function value: [(arrow_function) (function_expression)])
(pair key: (property_identifier) @function value: [(arrow_function) (function_expression)])
(assignment_expression
  left: (member_expression property: (property_identifier) @function)
  right: [(arrow_function) (function_expression)])

(call_expression function: (identifier) @function)
(call_expression function: (member_expression property: [(property_identifier) (private_property_identifier)] @function))
(decorator (identifier) @function)
