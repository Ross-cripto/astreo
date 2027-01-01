# The shell of a terminal of Astreo. What is yours goes in ~/.config/fish, which is of this task.
set -q fish_greeting; or set -g fish_greeting

if not test -e "$__fish_config_dir/functions/fish_prompt.fish"
	function fish_prompt
		set_color brblack
		printf '%s $ ' $ASTREO_BRANCH
		set_color normal
	end
end
