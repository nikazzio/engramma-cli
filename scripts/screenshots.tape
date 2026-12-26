# Record the terminal app on sample data: the tree, a sync preview and the archive review.
Output docs/assets/engramma-app.gif

Require bash
Require ttyd
Require ffmpeg

Set Shell bash
Set FontSize 16
Set Width 1240
Set Height 720
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 25ms

Hide
Type "unset CI NO_COLOR ENGRAMMA_ICONS; export TERM=xterm-256color COLORTERM=truecolor; bash scripts/sample-app.sh"
Enter
Wait+Screen@60s /Esc Quit/
Show
Sleep 2500ms
Screenshot docs/assets/engramma-app.png

# Open the workspace and move to the commands of one repository.
Down@350ms 6
Sleep 800ms
Right
Sleep 800ms
Down@350ms 2
Sleep 1500ms
Tab
Sleep 1500ms

# Read the effects of a sync, then leave without applying it.
Type "s"
Wait+Screen@30s /Apply sync to studio\/storefront/
Sleep 3500ms
Screenshot docs/assets/engramma-sync-preview.png
Right
Sleep 1500ms
Escape
Wait+Screen@30s /Esc Quit/
Sleep 800ms

# Compare the archive files side by side.
Type "a"
Wait+Screen@30s /Staging uses port 9090/
Sleep 4s
Escape
Wait+Screen@30s /Esc Quit/
Sleep 1500ms
