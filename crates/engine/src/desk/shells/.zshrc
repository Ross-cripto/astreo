# The shell of a terminal of Astreo. What is yours goes in ~/.zshrc, which is of this task.
HISTFILE=$HOME/.zsh_history
HISTSIZE=10000
SAVEHIST=10000
setopt inc_append_history hist_ignore_dups interactive_comments
# The wall does not let it lower the priority of what goes to the background.
unsetopt bg_nice

autoload -Uz compinit && compinit -i -d "$HOME/.zcompdump"

bindkey -e
bindkey '^[[H' beginning-of-line '^[OH' beginning-of-line '^[[F' end-of-line '^[OF' end-of-line
bindkey '^[[3~' delete-char '^[[1;3D' backward-word '^[[1;3C' forward-word
bindkey '^[[1;5D' backward-word '^[[1;5C' forward-word

PROMPT="%F{8}${ASTREO_BRANCH//\%/%%} \$%f "

[[ -r $HOME/.zshrc ]] && source "$HOME/.zshrc"
true
