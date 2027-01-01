["fun" "class" "object" "interface" "val" "var" "return" "if" "else" "when" "for" "while" "in" "is" "as" "import" "package" "override" "private" "public" "protected" "internal" "open" "abstract" "data" "suspend"] @keyword
[(string_literal) (multiline_string_literal) (character_literal)] @string
[(number_literal) (float_literal)] @number
(user_type (identifier) @type)
(function_declaration name: (identifier) @function)
(class_declaration name: (identifier) @type)
["(" ")" "{" "}" "[" "]" "." "," ":" ";"] @punctuation
