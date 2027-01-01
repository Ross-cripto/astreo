(raw_string_literal) @string
[(auto) (this)] @keyword
(namespace_identifier) @name
(function_declarator declarator: (destructor_name (identifier) @function) @function)
(function_declarator declarator: (qualified_identifier name: [(identifier) (field_identifier)] @function))
(function_declarator declarator: (qualified_identifier name: (qualified_identifier name: (identifier) @function)))
(call_expression function: (qualified_identifier name: (identifier) @function))
(template_function name: (identifier) @function)
(call_expression function: (field_expression field: (template_method name: (field_identifier) @function)))
