# Capture the real setup picker in an isolated archive.
Output docs/assets/agent-picker.gif

Require bash
Require ttyd
Require ffmpeg

Set Shell bash
Set FontSize 19
Set Width 940
Set Height 280
Set Padding 22
Set Theme "Catppuccin Mocha"
Set TypingSpeed 100ms
Hide
Type "source scripts/demo-env.sh && unset CI NO_COLOR ENGRAMMA_ICONS && export TERM=xterm-256color PS1='$ ' && clear"
Enter
Wait+Line@60s /\$\s*$/
Type "eng setup --wizard -n"
Enter
Wait+Line@30s /Symbols/
Enter
Wait+Line@30s /Choice/
Enter
Wait+Line@30s /Agents \[/
Type "?"
Enter
Wait+Screen@30s /Type to filter/
Show
Sleep 1s
Type "co"
Space
Sleep 2s
Screenshot docs/assets/agent-picker.png
Sleep 1s
