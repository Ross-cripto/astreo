(constant) @name
(comment) @comment
[(string) (regex) (subshell) (string_array) (symbol_array) (heredoc_body) (heredoc_beginning)] @string
[(simple_symbol) (delimited_symbol)] @string
(interpolation) @plain
[(integer) (float) (rational) (complex) (true) (false) (nil)] @number
[(self) (super)] @keyword

(class name: (constant) @type)
(module name: (constant) @type)
(scope_resolution name: (constant) @type)
(call receiver: (constant) @owner)
(call method: [(identifier) (constant)] @function)
(method name: (_) @function)
(singleton_method name: (_) @function)
