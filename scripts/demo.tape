# Records docs/assets/engramma-demo.gif and .png in a throwaway home with fake
# data. Run `make demo-gif` from the repository root.

Output docs/assets/engramma-demo.gif

Require bash
Require ttyd
Require ffmpeg

Set Shell bash
Set FontSize 18
Set Width 1080
Set Height 460
Set Padding 28
Set Theme "Catppuccin Mocha"
Set TypingSpeed 38ms

Hide
Type "source scripts/demo-env.sh && eng sync studio --yes --plain >/dev/null && eng note studio 'Staging uses port 8080' >/dev/null && echo 'courier = true' >> $XDG_CONFIG_HOME/engramma/config && unset NO_COLOR CI && export TERM=xterm-256color COLORTERM=truecolor PROMPT_COMMAND= PS1='$ ' && clear"
Enter
Wait+Line@60s /\$\s*$/
Show

Type "eng diff studio"
Enter
Wait+Line@30s /\$\s*$/
Sleep 3s

Hide
Type "clear"
Enter
Show
Type "eng save studio"
Enter
Wait+Line@30s /\$\s*$/
Sleep 3s

Type "eng save --push-only"
Enter
Wait+Line@30s /\$\s*$/
Sleep 3s

Hide
Type "clear"
Enter
Show
Type "eng status -v"
Enter
Wait+Line@30s /\$\s*$/
Sleep 3s
Screenshot docs/assets/engramma-demo.png
Sleep 1s
