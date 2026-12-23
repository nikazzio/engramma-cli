# Record the scoped sync preview in the terminal app.
Output docs/assets/engramma-app.gif

Require bash
Require ttyd
Require ffmpeg

Set Shell bash
Set FontSize 18
Set Width 1200
Set Height 620
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 25ms

Hide
Type "source scripts/demo-env.sh && unset CI NO_COLOR ENGRAMMA_ICONS && export TERM=xterm-256color PS1='$ ' && clear"
Enter
Wait+Line@60s /\$\s*$/
Type "eng app"
Enter
Wait+Screen@30s /Run history/
Show
Down
Up
Sleep 2s
Screenshot docs/assets/engramma-app.png
Enter
Wait+Screen@30s /Choose a workspace/
Sleep 700ms
Enter
Wait+Screen@30s /studio · Not on this computer/
Type "studio"
Enter
Wait+Screen@30s /Repository · catalog-api/
Sleep 1s
Down
Enter
Wait+Screen@30s /Review and apply sync/
Sleep 2s
Screenshot docs/assets/engramma-sync-preview.png
Down 2
Enter
Wait+Screen@30s /Apply sync to studio\/catalog-api/
Sleep 2s
Escape
Wait+Screen@30s /Review and apply sync/
Escape
Wait+Screen@30s /Repository · catalog-api · Not cloned/
Sleep 2s
