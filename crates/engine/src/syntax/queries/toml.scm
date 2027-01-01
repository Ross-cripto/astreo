(comment) @comment
[(bare_key) (quoted_key)] @keyword
(table [(bare_key) (quoted_key)] @type)
(table (dotted_key [(bare_key) (quoted_key)] @type))
(table_array_element [(bare_key) (quoted_key)] @type)
(table_array_element (dotted_key [(bare_key) (quoted_key)] @type))
(string) @string
[(integer) (float) (boolean)] @number
[(offset_date_time) (local_date_time) (local_date) (local_time)] @number
