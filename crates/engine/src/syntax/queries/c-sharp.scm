(identifier) @name
(predefined_type) @type
(comment) @comment
[(string_literal) (verbatim_string_literal) (raw_string_literal) (character_literal) (interpolated_string_expression)] @string
(interpolation) @plain
(interpolation_brace) @punctuation
[(integer_literal) (real_literal) (boolean_literal) (null_literal)] @number

(property_declaration name: (identifier) @plain)
(member_access_expression name: (identifier) @plain)
(type_parameter name: (identifier) @type)
(generic_name (identifier) @type)
(method_declaration name: (identifier) @function)
(constructor_declaration name: (identifier) @function)
(local_function_statement name: (identifier) @function)
(invocation_expression function: (identifier) @function)
(invocation_expression function: (generic_name (identifier) @function))
(invocation_expression function: (member_access_expression expression: (identifier) @owner))
(invocation_expression function: (member_access_expression name: (identifier) @function))
(invocation_expression function: (member_access_expression name: (generic_name (identifier) @function)))
(attribute name: (_) @attribute)
