(identifier) @name
((identifier) @keyword (#any-of? @keyword "self" "cls"))
(comment) @comment
(string) @string
(interpolation) @plain
[(integer) (float) (true) (false) (none)] @number

(type (identifier) @type)
(type (generic_type (identifier) @type))
(type (attribute attribute: (identifier) @type))
(class_definition name: (identifier) @type)
(class_definition superclasses: (argument_list (identifier) @type))
(class_definition superclasses: (argument_list (attribute attribute: (identifier) @type)))
(function_definition name: (identifier) @function)
(keyword_argument name: (identifier) @plain)

(attribute object: (identifier) @owner)
((attribute object: (identifier) @keyword) (#any-of? @keyword "self" "cls"))
(call function: (identifier) @call)
(call function: (attribute attribute: (identifier) @call))
(decorator (identifier) @function)
(decorator (attribute attribute: (identifier) @function))
