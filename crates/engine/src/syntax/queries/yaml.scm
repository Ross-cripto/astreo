(comment) @comment
[(double_quote_scalar) (single_quote_scalar) (block_scalar) (string_scalar)] @string
[(integer_scalar) (float_scalar) (boolean_scalar) (null_scalar) (timestamp_scalar)] @number
[(anchor_name) (alias_name) (tag)] @type
(block_mapping_pair key: (flow_node (plain_scalar (_) @keyword)))
(block_mapping_pair key: (flow_node [(double_quote_scalar) (single_quote_scalar)] @keyword))
(flow_pair key: (flow_node (plain_scalar (_) @keyword)))
(flow_pair key: (flow_node [(double_quote_scalar) (single_quote_scalar)] @keyword))
