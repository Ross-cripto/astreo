(name) @name
(variable_name) @attribute
(comment) @comment
(php_tag) @keyword
[(string) (encapsed_string) (heredoc) (nowdoc) (shell_command_expression)] @string
[(primitive_type) (cast_type)] @type
[(integer) (float) (boolean) (null)] @number

(class_declaration name: (name) @type)
(interface_declaration name: (name) @type)
(trait_declaration name: (name) @type)
(enum_declaration name: (name) @type)
(named_type (name) @type)
(object_creation_expression (name) @type)
(member_access_expression name: (name) @attribute)
(function_definition name: (name) @function)
(method_declaration name: (name) @function)
(function_call_expression function: (name) @function)
(member_call_expression name: (name) @function)
(nullsafe_member_call_expression name: (name) @function)
(scoped_call_expression scope: (name) @type)
(scoped_call_expression name: (name) @function)
(attribute (name) @attribute)
(variable_name (name) @attribute)
