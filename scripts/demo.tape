# Records docs/assets/engramma-demo.gif and .png in a throwaway home with fake
# data. Run `make demo-gif` from the repository root.

Output docs/assets/engramma-demo.gif

Require bash
Require ttyd
Require ffmpeg

Set Shell bash
Set FontSize 15
Set Width 1200
Set Height 560
Set Padding 28
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "source scripts/demo-env.sh && unset NO_COLOR CI && export TERM=xterm-256color COLORTERM=truecolor PROMPT_COMMAND= PS1='$ ' && clear"
Enter
Wait+Line@60s /\$\s*$/
Show

Type "eng sync studio --dry-run"
Sleep 400ms
Enter
Wait+Line@30s /\$\s*$/
Sleep 3s

Hide
Type "clear"
Enter
Show
Type "eng sync studio"
Sleep 400ms
Enter
Wait+Line@30s /\$\s*$/
Sleep 3s
Screenshot docs/assets/engramma-demo.png
Sleep 1s

Hide
Type "clear"
Enter
Show
Type "echo 'Staging runs on port 8080' >> ~/engramma-data/workspaces/studio/notes.md"
Enter
Type "eng save studio"
Sleep 400ms
Enter
Wait+Line@30s /\$\s*$/
Sleep 3s

Hide
Type "clear"
Enter
Show
Type "eng save studio"
Sleep 400ms
Enter
Wait+Line@30s /\$\s*$/
Sleep 4s
