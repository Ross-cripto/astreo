(identifier) @name
[(type_identifier) (integral_type) (floating_point_type) (boolean_type) (void_type)] @type
[(line_comment) (block_comment)] @comment
[(string_literal) (character_literal)] @string
(string_interpolation) @plain
[(decimal_integer_literal) (hex_integer_literal) (octal_integer_literal) (binary_integer_literal)] @number
[(decimal_floating_point_literal) (hex_floating_point_literal) (true) (false) (null_literal)] @number
[(this) (super)] @keyword
((type_identifier) @keyword (#eq? @keyword "var"))

(class_declaration name: (identifier) @type)
(interface_declaration name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(record_declaration name: (identifier) @type)
(method_declaration name: (identifier) @function)
(constructor_declaration name: (identifier) @function)
(method_invocation object: (identifier) @owner)
(method_invocation name: (identifier) @function)
(annotation name: (_) @attribute)
(marker_annotation name: (_) @attribute)
