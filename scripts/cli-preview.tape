# Record the direct CLI preview with terminal colors and static output.
Output docs/assets/engramma-cli.gif

Require bash
Require ttyd
Require ffmpeg

Set Shell bash
Set FontSize 18
Set Width 1200
Set Height 560
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 30ms

Hide
Type "source scripts/demo-env.sh && unset CI NO_COLOR ENGRAMMA_ICONS && export TERM=xterm-256color PS1='$ ' && clear"
Enter
Wait+Line@60s /\$\s*$/
Show
Type "eng sync studio --repo catalog-api --dry-run"
Enter
Wait+Screen@30s /dry run finished/
Sleep 3s
Screenshot docs/assets/engramma-cli.png
Sleep 1s

Hide
Type "eng sync studio --yes --plain >/dev/null 2>&1; cd ~/workspace/studio/catalog-api && echo 'Review deployment settings' > checklist.txt && clear"
Enter
Wait+Line@30s /\$\s*$/
Show
Type "eng diff studio --repo catalog-api --patch"
Enter
Wait+Screen@30s /\+Review deployment settings/
Sleep 3s
