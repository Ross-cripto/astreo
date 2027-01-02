(identifier) @name
[(type_identifier) (primitive_type) (lifetime)] @type
[(line_comment) (block_comment)] @comment
[(string_literal) (raw_string_literal) (char_literal)] @string
[(integer_literal) (float_literal) (boolean_literal)] @number
[(self) (super) (crate) (mutable_specifier)] @keyword

(lifetime (identifier) @type)
(scoped_identifier path: (identifier) @owner)
(enum_variant name: (identifier) @type)
(function_item name: (identifier) @function)
(function_signature_item name: (identifier) @function)
(macro_definition name: (identifier) @function)

(call_expression function: (identifier) @call)
(call_expression function: (scoped_identifier name: (identifier) @call))
(call_expression function: (field_expression field: (field_identifier) @function))
(generic_function function: (identifier) @call)
(generic_function function: (scoped_identifier name: (identifier) @call))
(generic_function function: (field_expression field: (field_identifier) @function))
(macro_invocation macro: (identifier) @function "!" @function)
(macro_invocation macro: (scoped_identifier name: (identifier) @function) "!" @function)
(token_tree (identifier) @call . (token_tree "("))

(attribute (identifier) @attribute)
(attribute (scoped_identifier) @attribute)
