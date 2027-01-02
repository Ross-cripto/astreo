(simple_identifier) @name
(type_identifier) @type
[(comment) (multiline_comment)] @comment
[(line_string_literal) (multi_line_string_literal) (raw_string_literal) (regex_literal)] @string
(interpolated_expression) @plain
[(integer_literal) (real_literal) (hex_literal) (oct_literal) (bin_literal) (boolean_literal) (nil_literal)] @number
[(throws) (else)] @keyword

(function_declaration name: (simple_identifier) @function)
(protocol_function_declaration name: (simple_identifier) @function)
; Inside a (call_expression), which is where they are, each of these takes 300 ms to load.
((simple_identifier) @call . (call_suffix))
((navigation_expression suffix: (navigation_suffix suffix: (simple_identifier) @call)) . (call_suffix))
(navigation_expression target: (simple_identifier) @owner)
(attribute (user_type (type_identifier) @attribute))
