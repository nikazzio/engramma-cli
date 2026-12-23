# Capture the same repository preview through the CLI and the terminal app.
Output dist/engramma-screenshot-frames.png

Require bash
Require ttyd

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
Type "eng sync studio --repo app --dry-run --non-interactive"
Enter
Wait+Line@30s /\$\s*$/
Show
Sleep 500ms
Screenshot docs/assets/engramma-cli.png

Type "clear && eng"
Enter
Wait+Screen@30s /Run history/
Down
Up
Sleep 1s
Screenshot docs/assets/engramma-app.png
Sleep 500ms
Hide
Enter
Wait+Screen@30s /Choose a workspace/
Enter
Wait+Screen@30s /studio · Not on this computer/
Type "studio"
Enter
Wait+Screen@30s /Repository · app/
Type "Repository"
Enter
Wait+Screen@30s /Review and apply sync/
Show
Sleep 500ms
Screenshot docs/assets/engramma-sync-preview.png
