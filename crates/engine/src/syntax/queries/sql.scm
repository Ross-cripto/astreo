[(comment) (marginalia)] @comment
(literal) @literal
(column_definition type: (_) @type)
[(int) (bigint) (smallint) (tinyint) (numeric) (decimal) (float) (double) (varchar) (char) (timestamp)] @type
(invocation (object_reference name: (identifier) @function))
(create_function (object_reference name: (identifier) @function))
(create_table (object_reference name: (identifier) @type))
(create_view (object_reference name: (identifier) @type))
