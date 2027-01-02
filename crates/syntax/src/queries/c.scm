(identifier) @name
[(type_identifier) (primitive_type) (sized_type_specifier)] @type
(comment) @comment
[(string_literal) (char_literal) (system_lib_string)] @string
[(number_literal) (null) (true) (false)] @number
(preproc_directive) @keyword

(function_declarator declarator: [(identifier) (field_identifier)] @function)
(preproc_function_def name: (identifier) @function)
(call_expression function: (identifier) @function)
(call_expression function: (field_expression field: (field_identifier) @function))
