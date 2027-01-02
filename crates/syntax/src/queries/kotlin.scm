(identifier) @name
(user_type (identifier) @type)
[(line_comment) (block_comment)] @comment
[(string_literal) (multiline_string_literal) (character_literal)] @string
(interpolation) @plain
[(number_literal) (float_literal)] @number

(class_declaration name: (identifier) @type)
(object_declaration name: (identifier) @type)
(function_declaration name: (identifier) @function)
(call_expression . (identifier) @call)
(navigation_expression . (identifier) @owner)
(call_expression . (navigation_expression (identifier) @call .))
(annotation (user_type (identifier) @attribute))
(annotation (constructor_invocation (user_type (identifier) @attribute)))
